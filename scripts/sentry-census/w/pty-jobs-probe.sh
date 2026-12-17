# census: compare=output
# Job control of an interactive bash in a pseudo-terminal, driven as a person drives it: jobs in the
# background and `jobs`, a foreground job stopped by ^Z and brought back by fg, stopped again and sent
# on by bg, an interrupt by ^C and the status it leaves, the foreground process group of the terminal
# as each program sees it, a window size change and its SIGWINCH, the terminal's modes, and a new
# session without a terminal. Each typed line prints markers that the shell computes ($((n))), so the
# echo of the typed line never holds one; the driver prints only the text between markers and waits
# for markers (or bash's own "Stopped") before it types on, so no line depends on prompts, echo or timing.
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
cat > "$d/job.py" <<'PY'
import errno, os, signal, sys
tag, mode, n = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else "", [0]
def fgq():
    try: return os.tcgetpgrp(0) == os.getpgrp()
    except OSError as e: return errno.errorcode[e.errno]
def block(s, text): os.write(1, ("<B%s%s>\n%s\n<E%s%s>\n" % (tag, s, text, tag, s)).encode())
if mode == "s":
    print("a session of its own:", os.getsid(0) == os.getpid())
    for name, f in (("open of /dev/tty", lambda: os.close(os.open("/dev/tty", os.O_RDWR))), ("tcgetpgrp of the terminal", lambda: os.tcgetpgrp(0))):
        try: f(); print(name + ": ok")
        except OSError as e: print(name + ":", errno.errorcode[e.errno])
    sys.exit(0)
def cont(s, f): n[0] += 1; block("c%d" % n[0], "continued; in the foreground group: %s" % fgq())
def intr(s, f): block("i", "SIGINT; in the foreground group: %s" % fgq()); signal.signal(signal.SIGINT, signal.SIG_DFL); os.kill(os.getpid(), signal.SIGINT)
def winch(s, f): block("w", "SIGWINCH; the size is %d rows %d columns" % os.get_terminal_size(0)[::-1]); sys.exit(0)
for sig, h in ((signal.SIGCONT, cont), (signal.SIGINT, intr), (signal.SIGWINCH, winch)): signal.signal(sig, h)
block("s", "running; in the foreground group: %s" % fgq())
while True: signal.pause()
PY
python3 - "$d" <<'PY'
import fcntl, os, select, signal, struct, sys, termios, time
d = sys.argv[1]
master, slave = os.openpty()
fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
pid = os.fork()
if pid == 0:
    os.close(master); os.setsid(); fcntl.ioctl(slave, termios.TIOCSCTTY, 0)
    for i in range(3): os.dup2(slave, i)
    os.close(slave); os.chdir(d)
    for s in signal.valid_signals():  # what the launcher left ignored or blocked is not the question
        if s not in (signal.SIGKILL, signal.SIGSTOP):
            try: signal.signal(s, signal.SIG_DFL)
            except (OSError, ValueError): pass
    signal.pthread_sigmask(signal.SIG_SETMASK, [])
    env = dict(PATH=os.environ["PATH"], HOME=os.environ.get("HOME", "/"), LANG="C.UTF-8", TERM="dumb", PS1="$ ", PS2="> ", HISTFILE="/dev/null", J=d + "/job.py")
    os.execve("/bin/bash", ["bash", "--norc", "--noprofile", "-i"], env)
os.close(slave)
buf = b""
def until(text):  # read until text came; the 60 s limit only keeps a broken run from hanging
    global buf
    end = time.monotonic() + 60
    while text.encode() not in buf:
        left = end - time.monotonic()
        try: data = os.read(master, 65536) if left > 0 and select.select([master], [], [], left)[0] else b""
        except OSError: data = b""
        if not data: print("no %s within 60 s" % text); return False
        buf += data
    return True
def cut(text): global buf; buf = buf[buf.find(text.encode()) + len(text):]
def show(tag):
    b, e = "<B%s>" % tag, "<E%s>" % tag
    if not until(e): return
    text = buf.decode("utf-8", "replace"); i = text.find(b)
    for line in text[i + len(b) if i >= 0 else 0:text.find(e)].replace("\r", "").split("\n"):
        if line.strip(): print(line.rstrip())
    cut(e)
def typed(s): os.write(master, s.encode())
def block(n, cmd): typed('echo "<B$((%d))>"; %s; echo "<E$((%d))>"\n' % (n, cmd, n)); show(n)
def stop(): typed("\x1a"); until("Stopped") and cut("Stopped")
typed("set +H\n")
print("== the shell and its terminal")
block(1, 'set -o | grep "^monitor"; [ $(ps -o tpgid= -p $$) -eq $(ps -o pgid= -p $$) ] && echo "the group of the shell owns the terminal"; stty size; tty -s && echo "standard input is a terminal"')
block(2, r'stty -a | tr " ;" "\n\n" | grep -xE -- "-?(isig|icanon|iexten|echo|echoe|echoctl|icrnl|ixon|opost|onlcr|tostop)" | tr "\n" " "; echo')
block(3, r'stty -a | tr ";" "\n" | sed -n "s/^ *\(intr\|eof\|susp\) = /\1 = /p" | tr "\n" " "; echo')
block(4, r'stty -icanon -echo; stty -a | tr " ;" "\n\n" | grep -xE -- "-?(icanon|echo)" | tr "\n" " "; stty icanon echo; echo')
print("== jobs in the background")
typed("sleep 1000 &\n"); typed("sleep 1001 &\n")
block(5, "jobs; jobs -p | wc -l")
typed("kill %1 %2; wait\n")
block(6, "echo jobs left $(jobs -p | wc -l)")
print("== ^Z, fg, ^Z again, bg")
typed('python3 "$J" 10\n'); show("10s")
stop(); block(11, "jobs; ps -o stat= -p $(jobs -p %1)")
typed("fg %1\n"); show("10c1")
stop(); typed("bg %1\n"); show("10c2")
block(12, "jobs")
typed("kill %1; wait\n")
block(13, "echo jobs left $(jobs -p | wc -l)")
print("== ^C")
typed('python3 "$J" 20\n'); show("20s")
typed("\x03"); show("20i")
typed('s=$?; echo "<B$((21))>"; echo "status $s, kill -l names $(kill -l $s)"; echo "<E$((21))>"\n'); show(21)
print("== a window size change")
typed('python3 "$J" 30\n'); show("30s")
fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0)); show("30w")
block(31, "stty size")
print("== a new session without a terminal")
block(40, 'setsid -w python3 "$J" 40 s; echo "status $?"')
typed("exit\n"); end = time.monotonic() + 30; st = None
while st is None and time.monotonic() < end:
    try: select.select([master], [], [], 0.2)[0] and os.read(master, 65536)
    except OSError: pass
    p, s = os.waitpid(pid, os.WNOHANG); st = s if p else None
print("== the end\nbash:", "did not exit" if st is None else "exit %d" % os.WEXITSTATUS(st) if os.WIFEXITED(st) else "signal %d" % os.WTERMSIG(st))
PY
echo "rc=$?"
