# census: compare=output
# The argument checks of the socket calls, each printed as its label, a colon and "ok", a count or
# the errno's name, under five section headers (26 lines, no status line):
#   - socketpair refuses unknown type flags and an unknown family; socket refuses a type at or past
#     the last and a protocol below 0, and names no protocol 256 of IPv4;
#   - bind refuses an address length past the size of struct sockaddr_storage before it reads the
#     pointer;
#   - recvmsg refuses a negative name length and MSG_CMSG_COMPAT; sendmmsg and recvmmsg check the
#     descriptor with no message too, and recvmmsg reads its count as a 32-bit value;
#   - TCP_REPAIR checks its length before the privilege, and answers on UDP and Unix sockets;
#   - a route netlink socket refuses a bind of another family, joins its last group and refuses a
#     group past it;
#   - urgent data on a Unix stream socket.
# Three lines differ on purpose: the sentry's route socket joins only the groups it lists, and its
# Unix sockets carry no urgent data. The probe runs as an unprivileged user, so TCP_REPAIR of a
# valid length answers as a caller without CAP_NET_ADMIN. It reaches no host: no socket connects
# or binds a port. The program calls the C library's socket wrappers on sockets that Python's own
# socket objects make, and recvmmsg once as a raw call.
python3 -u - <<'PY'
import ctypes
import errno
import socket

libc = ctypes.CDLL(None, use_errno=True)
c_int, c_uint, c_void_p, c_size_t = ctypes.c_int, ctypes.c_uint, ctypes.c_void_p, ctypes.c_size_t
libc.socketpair.argtypes = [c_int, c_int, c_int, c_void_p]
libc.socket.argtypes = [c_int, c_int, c_int]
libc.bind.argtypes = [c_int, c_void_p, c_uint]
libc.recvmsg.argtypes = [c_int, c_void_p, c_int]
libc.recvmsg.restype = ctypes.c_ssize_t
libc.sendmmsg.argtypes = [c_int, c_void_p, c_uint, c_int]
libc.recvmmsg.argtypes = [c_int, c_void_p, c_uint, c_int, c_void_p]
libc.setsockopt.argtypes = [c_int, c_int, c_int, c_void_p, c_uint]
libc.syscall.restype = ctypes.c_long

AF_UNIX, AF_INET, AF_NETLINK = 1, 2, 16
SOCK_STREAM = 1
MSG_DONTWAIT, MSG_CMSG_COMPAT = 0x40, 0x80000000
IPPROTO_TCP, TCP_REPAIR = 6, 19
SOL_NETLINK, NETLINK_ADD_MEMBERSHIP = 270, 1
RECVMMSG = 299  # x86-64


def name(e):
    return errno.errorcode.get(e, str(e))


def wrap(fn, *args):
    """A call of the C library: (result, errno)."""
    ctypes.set_errno(0)
    r = fn(*args)
    return r, ctypes.get_errno()


def rp(res):
    r, e = res
    return "ok" if r >= 0 else name(e)


def line(label, verdict):
    print(f"{label}: {verdict}")


def py(fn):
    """A call of Python's socket object: ok or the errno's name."""
    try:
        fn()
        return "ok"
    except OSError as exc:
        return name(exc.errno)


class MsgHdr(ctypes.Structure):
    _fields_ = [("name", c_void_p), ("namelen", c_uint), ("iov", c_void_p), ("iovlen", c_size_t),
                ("control", c_void_p), ("controllen", c_size_t), ("flags", c_int)]


class MMsgHdr(ctypes.Structure):
    _fields_ = [("hdr", MsgHdr), ("len", c_uint)]


class IoVec(ctypes.Structure):
    _fields_ = [("base", c_void_p), ("len", c_size_t)]


print("== socket and socketpair argument checks")
for label, family, kind in (("socketpair unknown type flag bits", AF_UNIX, SOCK_STREAM | 0x10000000),
                            ("socketpair unknown family", 411, SOCK_STREAM)):
    sv = (c_int * 2)(-1, -1)
    r, e = wrap(libc.socketpair, family, kind, 0, sv)
    line(label, rp((r, e)))
    if r == 0:
        socket.close(sv[0])
        socket.close(sv[1])
for label, kind, proto in (("socket AF_INET type 11", 11, 0), ("socket AF_INET type 15", 15, 0),
                           ("socket AF_INET protocol -1", SOCK_STREAM, -1),
                           ("socket AF_INET protocol 256", SOCK_STREAM, 256)):
    r, e = wrap(libc.socket, AF_INET, kind, proto)
    line(label, rp((r, e)))
    if r >= 0:
        socket.close(r)
with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
    line("bind bad pointer, length 200", rp(wrap(libc.bind, s.fileno(), 1, 200)))

print("== message calls")
a, b = socket.socketpair()
data = ctypes.create_string_buffer(16)
iov = IoVec(ctypes.addressof(data), 16)
namebuf = ctypes.create_string_buffer(64)
m = MsgHdr(ctypes.addressof(namebuf), 0xFFFFFFFF, ctypes.addressof(iov), 1, None, 0, 0)
line("recvmsg negative msg_namelen", rp(wrap(libc.recvmsg, a.fileno(), ctypes.byref(m), MSG_DONTWAIT)))
m2 = MsgHdr(None, 0, ctypes.addressof(iov), 1, None, 0, 0)
line("recvmsg MSG_CMSG_COMPAT", rp(wrap(libc.recvmsg, a.fileno(), ctypes.byref(m2),
                                        (MSG_CMSG_COMPAT | MSG_DONTWAIT) - (1 << 32))))
line("sendmmsg bad fd, vlen 0", rp(wrap(libc.sendmmsg, -1, None, 0, 0)))
line("recvmmsg bad fd, vlen 0", rp(wrap(libc.recvmmsg, -1, None, 0, 0, None)))
mm = MMsgHdr(MsgHdr(None, 0, ctypes.addressof(iov), 1, None, 0, 0), 0)
r, e = wrap(libc.syscall, ctypes.c_long(RECVMMSG), ctypes.c_long(a.fileno()), ctypes.byref(mm),
            ctypes.c_ulong(1 << 32), ctypes.c_long(MSG_DONTWAIT), ctypes.c_long(0))
line("recvmmsg vlen high bits only", str(r) if r >= 0 else name(e))
a.close()
b.close()

print("== TCP_REPAIR on each kind of socket")
one = c_int(1)
with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as t:
    line("TCP_REPAIR on TCP, optlen 0",
         rp(wrap(libc.setsockopt, t.fileno(), IPPROTO_TCP, TCP_REPAIR, ctypes.byref(one), 0)))
    line("TCP_REPAIR on TCP, optlen 4",
         rp(wrap(libc.setsockopt, t.fileno(), IPPROTO_TCP, TCP_REPAIR, ctypes.byref(one), 4)))
with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as u:
    line("TCP_REPAIR on UDP",
         rp(wrap(libc.setsockopt, u.fileno(), IPPROTO_TCP, TCP_REPAIR, ctypes.byref(one), 4)))
with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as x:
    line("TCP_REPAIR on Unix",
         rp(wrap(libc.setsockopt, x.fileno(), IPPROTO_TCP, TCP_REPAIR, ctypes.byref(one), 4)))

print("== route netlink")
try:
    nl = socket.socket(AF_NETLINK, socket.SOCK_RAW, 0)  # NETLINK_ROUTE
except OSError as exc:
    nl = None
    line("route netlink bind wrong family", name(exc.errno))
if nl is not None:
    addr = ctypes.create_string_buffer(12)  # struct sockaddr_nl with the family AF_INET
    ctypes.c_uint16.from_buffer(addr, 0).value = AF_INET
    line("route netlink bind wrong family", rp(wrap(libc.bind, nl.fileno(), addr, 12)))
    for group in (39, 40):
        g = c_int(group)
        line(f"route netlink add membership group {group}",
             rp(wrap(libc.setsockopt, nl.fileno(), SOL_NETLINK, NETLINK_ADD_MEMBERSHIP,
                     ctypes.byref(g), 4)))
    nl.close()

print("== MSG_OOB on a Unix socket")
first, second = socket.socketpair()
line("MSG_OOB send on a Unix stream", py(lambda: first.send(b"!", socket.MSG_OOB)))
line("MSG_OOB recv on a Unix stream", py(lambda: second.recv(1, socket.MSG_OOB)))
first.close()
second.close()
PY
