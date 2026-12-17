# census: compare=output
# Sockets as servers and clients use them, on the loopback: TCP both ways at once, half-close, resets,
# refused and non-blocking connects, accept4's flags, address reuse, SO_REUSEPORT across processes,
# server options; UDP sizes, truncation and the errors of a connected socket; IPv6 and the dual stack;
# Unix stream, datagram and sequenced-packet sockets with path and abstract names, descriptors and
# credentials passed between processes; epoll's edge trigger, one-shot and hang-ups; 1,000 connections
# at once and 19,200 pipelined requests; TLS; HTTP; then ss, ip and getent. Every transfer compares the
# bytes that arrive with those sent. No line shows a time, a port or a process id.
# Fixed loopback ports of this workload: 21100-21199.
export LC_ALL=C
umask 022
d=$(mktemp -d) || exit 2
trap 'rm -rf "$d"' EXIT
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 2 -subj /CN=localhost \
    -addext subjectAltName=DNS:localhost -keyout "$d/key.pem" -out "$d/cert.pem" >/dev/null 2>&1 || exit 2
python3 - "$d" "$d/cert.pem" "$d/key.pem" <<'PY' || echo "python: status $?"
import ctypes, errno, fcntl, http.client, http.server, os, random, resource, select, selectors, socket, ssl, stat, struct, sys, threading, time, warnings

warnings.simplefilter("ignore")
work, cert, key = sys.argv[1:4]
os.chdir(work)
L, PORT, U, SOL = "127.0.0.1", 21100, socket.AF_UNIX, socket.SOL_SOCKET
IP_PKTINFO, SO_TIMESTAMP, TCP = getattr(socket, "IP_PKTINFO", 8), 29, socket.IPPROTO_TCP
soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
want = 4096 if hard == resource.RLIM_INFINITY else min(hard, 4096)
if soft < want:
    resource.setrlimit(resource.RLIMIT_NOFILE, (want, hard))
rng = random.Random(20261216)
libc = ctypes.CDLL(None, use_errno=True)

def e(fn):
    """ok for no error, the result's text for a value, else the errno's name."""
    try:
        r = fn()
    except OSError as x:
        return errno.errorcode.get(x.errno, str(x.errno)) if x.errno else str(x)
    return "ok" if r is None or r == 0 else str(r)

def listener(port, fam=socket.AF_INET, host=L, backlog=128, v6only=None):
    s = socket.socket(fam, socket.SOCK_STREAM)
    s.setsockopt(SOL, socket.SO_REUSEADDR, 1)
    if v6only is not None:
        s.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, v6only)
    s.bind((host, port)); s.listen(backlog)
    return s

def pair(port, fam=socket.AF_INET, host=L):
    ls, c = listener(port, fam, host), socket.socket(fam, socket.SOCK_STREAM)
    c.connect((host, port)); s = ls.accept()[0]; ls.close()
    return c, s

def udp(port, fam=socket.AF_INET, host=L):
    u = socket.socket(fam, socket.SOCK_DGRAM); u.bind((host, port))
    return u

def recvn(s, n):
    buf = bytearray()
    while len(buf) < n and (k := s.recv(min(1 << 20, n - len(buf)))):
        buf += k
    return bytes(buf)

def run(*fns):
    ts = [threading.Thread(target=f) for f in fns]
    [t.start() for t in ts]; [t.join() for t in ts]

def duplex(a, b, da, db):
    got = {}
    run(lambda: a.sendall(da), lambda: b.sendall(db), lambda: got.update(b=recvn(b, len(da))), lambda: got.update(a=recvn(a, len(db))))
    return got.get("b") == da and got.get("a") == db

def wait_out(s):
    p = select.poll(); p.register(s, select.POLLOUT); p.poll(10000)

def fork(child):
    sys.stdout.flush()
    pid = os.fork()
    if pid == 0:
        try:
            child()
        finally:
            os._exit(0)
    return pid

def sendfile_all(sock, fd, size, got, s):
    def send():
        off = 0
        while off < size and (n := os.sendfile(sock.fileno(), fd, off, size - off)):
            off += n
    run(send, lambda: got.update(r=recvn(s, size)))

def tcp():
    print("== TCP")
    c, s = pair(PORT + 1)
    print("8 MiB both ways at once:", duplex(c, s, rng.randbytes(8 << 20), rng.randbytes(8 << 20)))
    c.close(), s.close()
    c, s = pair(PORT + 2)
    c.shutdown(socket.SHUT_WR)
    eof = s.recv(10) == b""
    print(f"half-close: the peer reads EOF {eof} and can still send {e(lambda: s.send(b'hello'))} bytes")
    recvn(c, 5), c.close(), s.close()
    c, s = pair(PORT + 3)
    c.setsockopt(SOL, socket.SO_LINGER, struct.pack("ii", 1, 0)); c.close()
    select.select([s], [], [], 5)
    print("a close with SO_LINGER 0: the peer reads", e(lambda: s.recv(10)))
    s.close()
    x = socket.socket()
    print("a connect to a closed port:", e(lambda: x.connect((L, PORT + 99))))
    x.close()
    ls, x = listener(PORT + 4), socket.socket()
    x.setblocking(False)
    r = x.connect_ex((L, PORT + 4))
    select.select([], [x], [], 5)
    print(f"a non-blocking connect: {errno.errorcode.get(r, r) if r else 'ok'} then SO_ERROR {x.getsockopt(SOL, socket.SO_ERROR)}")
    fd = libc.accept4(ls.fileno(), None, None, socket.SOCK_NONBLOCK | socket.SOCK_CLOEXEC)
    if fd < 0:
        print("accept4 SOCK_NONBLOCK|SOCK_CLOEXEC:", errno.errorcode.get(ctypes.get_errno()))
    else:
        fl, fdf = fcntl.fcntl(fd, fcntl.F_GETFL), fcntl.fcntl(fd, fcntl.F_GETFD)
        print("accept4 SOCK_NONBLOCK|SOCK_CLOEXEC:", "O_NONBLOCK" if fl & os.O_NONBLOCK else "blocking",
              "close-on-exec" if fdf & fcntl.FD_CLOEXEC else "inheritable")
        os.close(fd)
    x.close(), ls.close()

    c, s = pair(PORT + 5)
    c.send(b"peek"); select.select([s], [], [], 5)
    print("MSG_PEEK then read:", s.recv(4, socket.MSG_PEEK), s.recv(4))
    print("MSG_DONTWAIT on an empty socket:", e(lambda: s.recv(10, socket.MSG_DONTWAIT)))
    t = threading.Thread(target=lambda: (c.send(b"abc"), time.sleep(0.05), c.send(b"def")))
    t.start()
    print("MSG_WAITALL across two sends:", s.recv(6, socket.MSG_WAITALL))
    t.join()
    c.send(b"ab"), c.send(b"!", socket.MSG_OOB)
    select.select([], [], [s], 5)
    print("urgent data:", s.recv(1, socket.MSG_OOB), e(lambda: s.recv(1, socket.MSG_OOB)))
    recvn(s, 2)
    ls7 = listener(PORT + 7)
    for level, opt, v in ((TCP, socket.TCP_NODELAY, 1), (SOL, socket.SO_KEEPALIVE, 1), (TCP, socket.TCP_KEEPIDLE, 30), (SOL, socket.SO_RCVBUF, 65536)):
        c.setsockopt(level, opt, v)
    print("options: TCP_NODELAY", bool(c.getsockopt(TCP, socket.TCP_NODELAY)), "SO_KEEPALIVE", c.getsockopt(SOL, socket.SO_KEEPALIVE),
          "TCP_KEEPIDLE", c.getsockopt(TCP, socket.TCP_KEEPIDLE), "SO_RCVBUF doubled", c.getsockopt(SOL, socket.SO_RCVBUF) == 131072,
          "SO_TYPE", c.getsockopt(SOL, socket.SO_TYPE) == socket.SOCK_STREAM, "SO_ACCEPTCONN", ls7.getsockopt(SOL, socket.SO_ACCEPTCONN))
    print("TCP_INFO state established:", c.getsockopt(TCP, socket.TCP_INFO, 104)[0] == 1)
    print("names agree:", c.getsockname() == s.getpeername() and c.getpeername() == s.getsockname())
    data, got = rng.randbytes(300000), {}
    with open("sf.bin", "wb") as f:
        f.write(data)
    fd = os.open("sf.bin", os.O_RDONLY)
    sendfile_all(c, fd, len(data), got, s)
    print("sendfile to a socket:", got.get("r") == data)
    os.close(fd), c.close(), s.close()

    ls = listener(PORT + 6)
    c = socket.create_connection((L, PORT + 6))
    s = ls.accept()[0]
    s.close(), c.recv(1), c.close(), ls.close()  # the side that closed first waits in TIME_WAIT
    r, b2, b3 = socket.socket(), socket.socket(), socket.socket()
    r.setsockopt(SOL, socket.SO_REUSEADDR, 1)
    print("rebind with SO_REUSEADDR right after a close:", e(lambda: r.bind((L, PORT + 6))))
    print("a second bind of one port:", e(lambda: b2.bind((L, PORT + 7))))
    print("bind below 1024 as a user:", e(lambda: b3.bind((L, 999))))
    r.close(), b2.close(), b3.close(), ls7.close()

    # Four processes listen on one port; each counts what it accepted and answered.
    (ctl_r, ctl_w), (res_r, res_w), (rdy_r, rdy_w) = os.pipe(), os.pipe(), os.pipe()

    def child():
        os.close(ctl_w)
        ls = socket.socket()
        ls.setsockopt(SOL, socket.SO_REUSEADDR, 1); ls.setsockopt(SOL, socket.SO_REUSEPORT, 1)
        ls.bind((L, PORT + 8)); ls.listen(128)
        os.write(rdy_w, b"r")
        n = 0
        while ls in select.select([ls, ctl_r], [], [])[0]:  # until the parent closes the control pipe
            conn = ls.accept()[0]
            conn.sendall(conn.recv(1)); conn.close()
            n += 1
        os.write(res_w, struct.pack("i", n))

    kids, got, answered, counted = [fork(child) for _ in range(4)], b"", 0, 0
    os.close(ctl_r)
    while len(got) < 4:
        got += os.read(rdy_r, 4 - len(got))
    for i in range(400):
        with socket.create_connection((L, PORT + 8)) as k:
            k.sendall(b"x")
            answered += k.recv(1) == b"x"
    os.close(ctl_w)
    for _ in range(4):
        counted += struct.unpack("i", os.read(res_r, 4))[0]
    [os.waitpid(k, 0) for k in kids]
    print(f"SO_REUSEPORT, 4 processes: 400 connections answered {answered} counted by the listeners {counted}")

def udp_section():
    print("== UDP")
    u1, u2, a1 = udp(PORT + 10), udp(PORT + 11), (L, PORT + 10)
    u1.settimeout(5)
    big = rng.randbytes(65507)
    u2.sendto(big, a1)
    print("a datagram of 65507 bytes arrives whole:", u1.recv(70000) == big)
    print("65508 bytes:", e(lambda: u2.sendto(big + b"x", a1)))
    u2.sendto(b"t" * 1000, a1)
    print("MSG_TRUNC gives the whole length:", u1.recv_into(bytearray(10), 10, socket.MSG_TRUNC))
    u2.sendto(b"0123456789abcdef", a1)
    data, anc, flags, _ = u1.recvmsg(10)
    print("a short buffer sets MSG_TRUNC:", bool(flags & socket.MSG_TRUNC), data)
    for name, level, opt in (("IP_PKTINFO", socket.IPPROTO_IP, IP_PKTINFO), ("SO_TIMESTAMP", SOL, SO_TIMESTAMP)):
        u1.setsockopt(level, opt, 1)
        u2.sendto(b"m", a1)
        anc = u1.recvmsg(100, 1024)[1]
        print(f"{name}: a message", any(lv == level and (t == opt or t == 63 and opt == SO_TIMESTAMP) for lv, t, _ in anc))
        u1.setsockopt(level, opt, 0)
    u3, u4 = socket.socket(socket.AF_INET, socket.SOCK_DGRAM), socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    u3.connect((L, PORT + 98)); u3.send(b"x"); u3.settimeout(5)
    print("a connected UDP socket to a closed port:", e(lambda: u3.recv(10)))
    print("a broadcast without SO_BROADCAST:", e(lambda: u4.sendto(b"b", ("127.255.255.255", PORT + 12)) and None))
    u4.setsockopt(SOL, socket.SO_BROADCAST, 1)
    print("with it:", e(lambda: u4.sendto(b"b", ("127.255.255.255", PORT + 12)) and None))
    for i in range(100):
        u2.sendto(struct.pack("!I", i), a1)
    got = []
    try:
        while len(got) < 100:
            got.append(struct.unpack("!I", u1.recv(10))[0])
    except OSError:
        pass
    print("100 datagrams in a row: received", len(got), "in order", got == list(range(100)))
    [u.close() for u in (u1, u2, u3, u4)]

def ipv6():
    print("== IPv6 and the dual stack")
    c, s = pair(PORT + 20, socket.AF_INET6, "::1")
    c.send(b"six")
    print("::1:", recvn(s, 3), s.getpeername()[0])
    c.close(), s.close()
    ls = listener(PORT + 21, socket.AF_INET6, "::", v6only=0)
    c = socket.create_connection((L, PORT + 21))
    s, addr = ls.accept()
    print("dual stack: an IPv4 peer reads as", addr[0])
    c.close(), s.close(), ls.close()
    ls, x = listener(PORT + 22, socket.AF_INET6, "::", v6only=1), socket.socket()
    print("IPV6_V6ONLY: an IPv4 connect", e(lambda: x.connect((L, PORT + 22))))
    x.close(), ls.close()
    v1, v2 = udp(PORT + 23, socket.AF_INET6, "::1"), udp(PORT + 24, socket.AF_INET6, "::1")
    v2.sendto(b"udp6", ("::1", PORT + 23))
    print("UDP over ::1:", v1.recv(100))
    v1.close(), v2.close()
    print("getaddrinfo localhost:", [a[4][0] for a in socket.getaddrinfo("localhost", None, 0, socket.SOCK_STREAM)])

def unix():
    print("== Unix sockets")
    u, cl, z = socket.socket(U), socket.socket(U), socket.socket(U)
    u.bind("s1"); u.listen(8)
    st = os.stat("s1")
    print("a path socket's mode is a socket:", oct(st.st_mode) if stat.S_ISSOCK(st.st_mode) else "not a socket")
    print("a second bind of the path:", e(lambda: socket.socket(U).bind("s1")))
    cl.connect("s1")
    sv = u.accept()[0]
    pid, uid, gid = struct.unpack("3i", sv.getsockopt(SOL, socket.SO_PEERCRED, 12))
    print("SO_PEERCRED: own pid", pid == os.getpid(), "own uid", uid == os.getuid())
    data, got = rng.randbytes(1 << 20), {}
    run(lambda: cl.sendall(data), lambda: got.update(r=recvn(sv, len(data))))
    print("1 MiB over a stream:", got.get("r") == data)
    z.bind("s0"); z.listen(1); os.chmod("s0", 0)
    print("a connect to a socket of mode 0:", e(lambda: socket.socket(U).connect("s0")))
    print("a connect to no socket:", e(lambda: socket.socket(U).connect("nosuch")))

    def long_path():
        a, b = socket.socket(U), socket.socket(U)
        a.bind("p" * 107); a.listen(1); b.connect("p" * 107)

    print("a path of 107 bytes:", e(long_path))
    ab, ac, au = socket.socket(U), socket.socket(U), socket.socket(U, socket.SOCK_DGRAM)
    ab.bind(b"\0census-net-probe"); ab.listen(1); ac.connect(b"\0census-net-probe")
    print("an abstract name:", ac.getpeername())
    au.bind("")
    print("autobind: an abstract name of", len(au.getsockname()), "bytes")
    a, b = socket.socketpair(U, socket.SOCK_SEQPACKET)
    a.send(b"one"), a.send(b"two")
    print("SOCK_SEQPACKET keeps records:", b.recv(100), b.recv(100))
    a.close()
    print("then EOF:", b.recv(100))
    a, b = socket.socketpair(U, socket.SOCK_DGRAM)
    a.send(b"alpha"), a.send(b"beta")
    print("a datagram pair keeps messages:", b.recv(100) == b"alpha", b.recv(100))
    a, b = socket.socketpair(U)
    (r1, w1), (r2, w2) = os.pipe(), os.pipe()
    os.write(w1, b"first"), os.write(w2, b"second"), os.close(w1), os.close(w2)

    def child():  # reads each descriptor it was given and sends back what it read
        a.close()
        msg, fds, _, _ = socket.recv_fds(b, 100, 4)
        parts = []
        for f in fds:
            chunk = b""
            while k := os.read(f, 100):
                chunk += k
            parts.append(chunk)
        b.sendall(b"|".join(parts) + b"#" + msg)

    pid, ans = fork(child), b""
    b.close()
    socket.send_fds(a, [b"fds"], [r1, r2])
    os.close(r1), os.close(r2)
    while k := a.recv(100):
        ans += k
    os.waitpid(pid, 0)
    body, _, msg = ans.partition(b"#")
    print("SCM_RIGHTS to a child:", body.split(b"|"), msg)
    a, b = socket.socketpair(U, socket.SOCK_DGRAM)
    b.setsockopt(SOL, socket.SO_PASSCRED, 1)
    a.sendmsg([b"cred"], [(SOL, socket.SCM_CREDENTIALS, struct.pack("3i", os.getpid(), os.getuid(), os.getgid()))])
    anc = b.recvmsg(100, socket.CMSG_SPACE(12))[1]
    cp, cu, _ = next((struct.unpack("3i", dd[:12]) for lv, t, dd in anc if t == socket.SCM_CREDENTIALS), (0, -1, -1))
    print("SCM_CREDENTIALS: own pid", cp == os.getpid(), "own uid", cu == os.getuid())
    other = struct.pack("3i", 1, os.getuid(), os.getgid())
    print("SCM_CREDENTIALS naming another process as a user:", e(lambda: a.sendmsg([b"x"], [(SOL, socket.SCM_CREDENTIALS, other)]) and None))

def epoll():
    print("== epoll")
    (a, b), (c, dd), (e1, e2) = socket.socketpair(U), socket.socketpair(U), socket.socketpair(U)
    ep, ep2, ep3 = select.epoll(), select.epoll(), select.epoll()
    ep.register(b, select.EPOLLIN | select.EPOLLET)
    a.send(b"1"); n1 = len(ep.poll(5))
    a.send(b"2"); n2 = len(ep.poll(5))
    print("edge trigger: an event per arrival", n1, n2, "none while unread", len(ep.poll(0.1)))
    ep2.register(dd, select.EPOLLIN | select.EPOLLONESHOT)
    c.send(b"x")
    first, disarmed = len(ep2.poll(5)), len(ep2.poll(0.1))
    ep2.modify(dd, select.EPOLLIN | select.EPOLLONESHOT)
    print("one-shot: first", first, "disarmed", disarmed, "rearmed", len(ep2.poll(5)))
    ep3.register(e2, select.EPOLLIN | select.EPOLLRDHUP)
    e1.shutdown(socket.SHUT_WR)
    print("a peer's half-close: EPOLLRDHUP", any(m & select.EPOLLRDHUP for _, m in ep3.poll(5)))
    e1.close()
    print("its close: EPOLLHUP", any(m & select.EPOLLHUP for _, m in ep3.poll(5)))
    r, w = os.pipe()
    os.close(w)
    p = select.poll(); p.register(r, select.POLLIN)
    print("poll of a pipe without a writer: POLLHUP", any(m & select.POLLHUP for _, m in p.poll(5000)))
    [x.close() for x in (a, b, c, dd, e2, ep, ep2, ep3)]
    os.close(r)

def send_groups(to, parts, vec):  # 7 pieces a call; a short count sends the rest plainly
    for i in range(0, len(parts), 7):
        group = parts[i:i + 7]
        rest = b"".join(group)[os.writev(to, group) if vec else to.sendmsg(group):]
        while rest:
            rest = rest[os.write(to, rest) if vec else to.send(rest):]

def recv_uneven(sock, total, vec):  # through 6 buffers of other uneven sizes
    out, bufs = bytearray(), [bytearray(z) for z in (1, 777, 4096, 13, 65536, 3001)]
    while len(out) < total and (n := os.readv(sock.fileno(), bufs) if vec else sock.recvmsg_into(bufs)[0]):
        for bb in bufs:
            take = min(n, len(bb))
            out += bb[:take]; n -= take
            if n == 0:
                break
    return bytes(out)

def content():
    print("== content")
    for label, (a, b) in (("TCP", pair(PORT + 30)), ("a Unix stream", socket.socketpair(U))):
        data, got, at, parts = rng.randbytes(3 << 20), {}, 0, []
        cuts = sorted(rng.sample(range(1, len(data)), 299)) + [len(data)]
        for z in cuts:
            parts.append(data[at:z]); at = z
        run(lambda: send_groups(a, parts, False), lambda: got.update(m=recv_uneven(b, len(data), False)))
        run(lambda: send_groups(a.fileno(), parts, True), lambda: got.update(v=recv_uneven(b, len(data), True)))
        print(f"3 MiB in 300 uneven pieces over {label}: sendmsg and recvmsg_into {got.get('m') == data}, writev and readv {got.get('v') == data}")
        a.close(), b.close()
    a, b = socket.socketpair(U, socket.SOCK_SEQPACKET)
    a.sendmsg([b"rec-", b"ord-", b"whole"])
    print("a record sent in 3 pieces arrives whole:", b.recv(100) == b"rec-ord-whole")
    a.close(), b.close()
    r, w, wrong = udp(PORT + 31), udp(PORT + 32), 0
    r.settimeout(5)
    for i in range(300):
        z = rng.randrange(1, 9000)
        dg = rng.randbytes(z)
        c1, c2 = sorted(rng.randrange(0, z + 1) for _ in range(2))
        w.sendmsg([dg[:c1], dg[c1:c2], dg[c2:]], [], 0, (L, PORT + 31))
        try:
            wrong += r.recv(65536) != dg
        except OSError:
            wrong += 1
    print("300 UDP datagrams of random sizes, each sent in 3 pieces: wrong", wrong)
    r.close(), w.close()
    for label, (a, b) in (("TCP", pair(PORT + 33)), ("a Unix stream", socket.socketpair(U))):
        data, got = rng.randbytes(16 << 20), bytearray()

        def reader():
            while len(got) < len(data) and (k := b.recv(65536)):
                got.extend(k); time.sleep(0.0005)

        def writer():
            a.setblocking(False)
            mv, off = memoryview(data), 0
            while off < len(data):
                try:
                    off += a.send(mv[off:off + (1 << 20)])
                except BlockingIOError:
                    wait_out(a)

        run(writer, reader)
        print(f"16 MiB from a non-blocking socket to a slow reader over {label}: {bytes(got) == data}")
        a.close(), b.close()
    ls, conns = listener(PORT + 34), []
    for _ in range(8):
        c = socket.create_connection((L, PORT + 34))
        conns.append((c, ls.accept()[0]))
    ls.close()
    datas, ok = [(rng.randbytes(4 << 20), rng.randbytes(4 << 20)) for _ in range(8)], [False] * 8

    def work(i):
        ok[i] = duplex(conns[i][0], conns[i][1], *datas[i])

    run(*[lambda i=i: work(i) for i in range(8)])
    print("8 threads, each 4 MiB both ways over its own connection:", sum(ok), "right")
    [(c.close(), s.close()) for c, s in conns]
    c, s = pair(PORT + 35)
    data = rng.randbytes(1 << 20)
    fo, (pr, pw) = os.open("spliced.bin", os.O_RDWR | os.O_CREAT | os.O_TRUNC, 0o644), os.pipe()

    def spl():
        while n := os.splice(s.fileno(), pw, 65536):
            while n:
                n -= os.splice(pr, fo, n)

    run(lambda: (c.sendall(data), c.shutdown(socket.SHUT_WR)), spl)
    print("splice from a socket through a pipe into a file:", os.pread(fo, len(data) + 1, 0) == data)
    [os.close(x) for x in (fo, pr, pw)]
    c.close(), s.close()
    data, got = rng.randbytes(4 << 20), {}
    with open("sf4.bin", "wb") as f:
        f.write(data)
    c, s = pair(PORT + 36)
    fd = os.open("sf4.bin", os.O_RDONLY)
    sendfile_all(c, fd, len(data), got, s)
    print("sendfile of 4 MiB from a file to a socket:", got.get("r") == data)
    os.close(fd), c.close(), s.close()
    # A null offset: the file's own position moves by what the socket took, a short send included.
    c, s = pair(PORT + 37)
    fd, got, agree = os.open("sf4.bin", os.O_RDONLY), {}, []

    def nooff():
        c.setblocking(False)
        count = 0
        while count < len(data):
            try:
                n = os.sendfile(c.fileno(), fd, None, len(data) - count)
            except BlockingIOError:
                wait_out(c)
                continue
            if n == 0:
                break
            count += n
            agree.append(os.lseek(fd, 0, os.SEEK_CUR) == count)

    run(nooff, lambda: got.update(r=recvn(s, len(data))))
    print("sendfile with no offset into a non-blocking socket keeps the input after what it sent:", bool(agree) and all(agree), got.get("r") == data)
    os.close(fd), c.close(), s.close()

def serve(ls, stop_r):
    """Answers each 32-byte record with its bytes reversed, on every connection at once."""
    ls.setblocking(False)
    ep, conns, bufs = select.epoll(), {}, {}
    ep.register(ls.fileno(), select.EPOLLIN); ep.register(stop_r, select.EPOLLIN)
    while True:
        for fd, _ in ep.poll():
            if fd == stop_r:
                return
            if fd == ls.fileno():
                while True:
                    try:
                        c = ls.accept()[0]
                    except BlockingIOError:
                        break
                    c.setblocking(True)
                    conns[c.fileno()], bufs[c.fileno()] = c, bytearray()
                    ep.register(c.fileno(), select.EPOLLIN)
                continue
            c, b = conns[fd], bufs[fd]
            try:
                k = c.recv(65536)
            except OSError:
                k = b""
            if not k:
                ep.unregister(fd); c.close()
                del conns[fd], bufs[fd]
                continue
            b += k
            m = len(b) // 32 * 32
            if m:
                c.sendall(rev(b[:m])); del b[:m]

def rev(b):
    return b"".join(bytes(b[i:i + 32][::-1]) for i in range(0, len(b), 32))

def many():
    print("== 1000 connections at once")
    ls, (stop_r, stop_w) = listener(PORT + 40, backlog=1100), os.pipe()
    pid = fork(lambda: serve(ls, stop_r))
    ls.close(), os.close(stop_r)
    socks = [socket.create_connection((L, PORT + 40)) for _ in range(1000)]
    msgs = [rng.randbytes(4096) for _ in range(1000)]
    [s.sendall(m) for s, m in zip(socks, msgs)]
    print("echo of 4 KiB over 1000 connections:", sum(recvn(s, 4096) == rev(m) for s, m in zip(socks, msgs)), "right")
    [s.close() for s in socks]
    sel, right, done = selectors.DefaultSelector(), 0, 0

    def req(i, j):
        return (b"%04d:%06d:" % (i, j)).ljust(32, b".")

    conns = [socket.create_connection((L, PORT + 40)) for _ in range(64)]
    for i, c in enumerate(conns):
        sel.register(c, selectors.EVENT_READ, {"i": i, "sent": 10, "got": 0, "buf": bytearray()})
        c.sendall(b"".join(req(i, j) for j in range(10)))
    while done < 64 * 300 and (events := sel.select(10)):
        for k, _ in events:
            st, c = k.data, k.fileobj
            if not (data := c.recv(65536)):
                sel.unregister(c)
                continue
            st["buf"] += data
            while len(st["buf"]) >= 32:
                ans = bytes(st["buf"][:32])
                del st["buf"][:32]
                right += ans == req(st["i"], st["got"])[::-1]
                st["got"] += 1; done += 1
                if st["sent"] < 300:
                    c.sendall(req(st["i"], st["sent"])); st["sent"] += 1
    print("64 connections, 300 requests each, 10 ahead of their answers:", right, "of 19200 right")
    [c.close() for c in conns]
    os.write(stop_w, b"x"); os.waitpid(pid, 0)

def tls():
    print("== TLS")
    sctx, cctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER), ssl.create_default_context(cafile=cert)
    sctx.load_cert_chain(cert, key)
    cctx.verify_flags &= ~ssl.VERIFY_X509_STRICT
    ls = listener(PORT + 50)

    def server():
        for _ in range(3):
            with sctx.wrap_socket(ls.accept()[0], server_side=True) as t:
                t.sendall(recvn(t, 1 << 20)[::-1])

    th, right, versions = threading.Thread(target=server), 0, []
    th.start()
    for _ in range(3):
        payload = rng.randbytes(1 << 20)
        with cctx.wrap_socket(socket.create_connection((L, PORT + 50)), server_hostname="localhost") as t:
            t.sendall(payload)
            right += recvn(t, 1 << 20) == payload[::-1]
            versions.append(t.version())
    th.join(), ls.close()
    print(f"TLS: 3 connections of 1 MiB {right} right, {versions}")

def http_section():
    print("== HTTP")

    class H(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            body = (self.path + "\n").encode() * 100
            self.send_response(200); self.send_header("Content-Length", str(len(body))); self.end_headers()
            self.wfile.write(body)

        def log_message(self, *a):
            pass

    srv = http.server.ThreadingHTTPServer((L, PORT + 60), H)
    th, right, lock = threading.Thread(target=srv.serve_forever, kwargs={"poll_interval": 0.05}), [0], threading.Lock()
    th.start()

    def client(k):
        for i in range(k, 200, 16):
            cn = http.client.HTTPConnection(L, PORT + 60, timeout=30)
            cn.request("GET", f"/r{i}")
            resp = cn.getresponse(); body = resp.read(); cn.close()
            if resp.status == 200 and body == f"/r{i}\n".encode() * 100:
                with lock:
                    right[0] += 1

    run(*[lambda k=k: client(k) for k in range(16)])
    srv.shutdown(), srv.server_close(), th.join()
    print("HTTP: 200 requests from 16 threads:", right[0], "right")

for section in (tcp, udp_section, ipv6, unix, epoll, content, many, tls, http_section):
    try:
        section()
    except Exception as x:
        print(f"{section.__name__}: {type(x).__name__} {errno.errorcode.get(getattr(x, 'errno', None) or 0, x)}")
    sys.stdout.flush()
PY
echo "== the tools"
if ss -tln >/dev/null; then echo "ss -tln: ok"; else echo "ss -tln: status $?"; fi
ip -o addr show dev lo | awk '{print $2, $3, $4}'
getent hosts localhost | awk '{print $1}' | sort | head -2
exit 0
