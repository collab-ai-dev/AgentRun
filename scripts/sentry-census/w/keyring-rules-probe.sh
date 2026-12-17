# census: compare=output
# The rules of possession of a session keyring and the widths of two arguments of keyctl, through
# raw keyctl calls. The special id of the session keyring is possessed whatever its rights; its own
# id is possessed where any class of the caller may search it; an id below 1 that is no special id,
# and the group's special id, are refused with EINVAL; the command is an int and a description's
# size an unsigned int, so their upper halves count for nothing. The program joins a session keyring
# of its own and never prints its id; 15 lines, the last the status. (LC_ALL: the label "join".)
export LC_ALL=C
echo "== the session keyring's rules"
python3 - <<'PY'
import ctypes, errno

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long
KEYCTL, SESSION = 250, -3  # the x86-64 call number; the session keyring's special id
GET_KEYRING_ID, JOIN_SESSION_KEYRING, SETPERM, DESCRIBE = 0, 1, 5, 6
POS_VIEW, POS_SETATTR, USR_SEARCH = 0x01000000, 0x20000000, 0x00080000


def keyctl(*args):
    ctypes.set_errno(0)
    a = [x if not isinstance(x, int) else ctypes.c_ulong(x & ((1 << 64) - 1)) for x in args]
    r = libc.syscall(ctypes.c_long(KEYCTL), *a)
    return r, ("ok" if r >= 0 else errno.errorcode.get(ctypes.get_errno(), str(ctypes.get_errno())))


sid, v = keyctl(JOIN_SESSION_KEYRING, 0)
print("join:", v, flush=True)
print("setperm, the possessor's view and setattr:", keyctl(SETPERM, SESSION, POS_VIEW | POS_SETATTR)[1], flush=True)
print("describe by the special id:", keyctl(DESCRIBE, SESSION, 0, 0)[1], flush=True)
print("describe by the id:", keyctl(DESCRIBE, sid, 0, 0)[1], flush=True)
print("setperm, and the owner's search:", keyctl(SETPERM, SESSION, POS_VIEW | POS_SETATTR | USR_SEARCH)[1], flush=True)
print("describe by the id:", keyctl(DESCRIBE, sid, 0, 0)[1], flush=True)
print("the command's upper half:", sid >= 0 and keyctl(GET_KEYRING_ID + (1 << 32), SESSION, 0)[0] == sid, flush=True)
for label, size in (("the size's upper half:", 1 << 32), ("a size of 64:", 64)):
    buf = ctypes.create_string_buffer(b"\xaa" * 64, 64)
    v = keyctl(DESCRIBE, sid, buf, size)[1]
    print(label, v, "buffer kept:", buf.raw == b"\xaa" * 64, flush=True)
for label, kid in (("0", 0), ("the group's", -6), ("-9", -9), ("INT_MIN", -(1 << 31))):
    print(f"describe of {label}:", keyctl(DESCRIBE, kid, 0, 0)[1], flush=True)
PY
echo "rc=$?"
