# census: compare=output
# A fault of a traced thread stops it for its tracer before the signal is delivered, as a
# debugger's breakpoint needs: an int3 gives a SIGTRAP stop, a resume with no signal goes on past
# the breakpoint, and a resume with the signal ends the tracee by it. The tracer and the tracee
# are Python calling the C library's ptrace through ctypes; each line is a status or the exit code.
echo "== int3 under a tracer"
python3 - <<'PY'
import ctypes, os, resource, signal

libc = ctypes.CDLL("libc.so.6", use_errno=True)
libc.ptrace.restype = ctypes.c_long
libc.ptrace.argtypes = [ctypes.c_long, ctypes.c_long, ctypes.c_void_p, ctypes.c_void_p]
libc.mmap.restype = ctypes.c_void_p
libc.mmap.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_long]
PTRACE_TRACEME, PTRACE_CONT = 0, 7


def status(st):
    if os.WIFSTOPPED(st):
        return f"stopped by {os.WSTOPSIG(st)}"
    if os.WIFEXITED(st):
        return f"exited {os.WEXITSTATUS(st)}"
    if os.WIFSIGNALED(st):
        return f"killed by {os.WTERMSIG(st)}"
    return f"status {st:#x}"


def tracee():
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))  # the SIGTRAP end leaves no core file
    libc.ptrace(PTRACE_TRACEME, 0, None, None)
    os.kill(os.getpid(), signal.SIGSTOP)
    page = libc.mmap(None, 4096, 7, 0x22, -1, 0)  # read, write, execute; private, anonymous
    ctypes.memmove(page, b"\xcc\xc3", 2)  # int3, then ret
    ctypes.CFUNCTYPE(None)(page)()
    os._exit(7)


for resume in (0, signal.SIGTRAP):
    pid = os.fork()
    if pid == 0:
        try:
            tracee()
        finally:
            os._exit(9)
    st = os.waitpid(pid, 0)[1]
    print(f"first: {status(st)}", flush=True)
    libc.ptrace(PTRACE_CONT, pid, None, None)
    st = os.waitpid(pid, 0)[1]
    print(f"at int3: {status(st)}", flush=True)
    if os.WIFSTOPPED(st):
        libc.ptrace(PTRACE_CONT, pid, None, int(resume))
        st = os.waitpid(pid, 0)[1]
    print(f"resumed with {int(resume)}: {status(st)}", flush=True)
    if os.WIFSTOPPED(st):
        os.kill(pid, signal.SIGKILL)
        os.waitpid(pid, 0)
PY
echo "rc=$?"
