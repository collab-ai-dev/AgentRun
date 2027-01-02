# census: compare=output
# Job control of an interactive bash in a pseudo-terminal, driven as a person drives it: a job in the
# background and jobs, kill %1 and its status, a stop of the foreground job by ^Z and its status, bg,
# fg and an interrupt by ^C, a subshell that traps INT, the foreground process group of the terminal, a
# window size change and SIGWINCH sent to the shell, canonical and raw modes, read -n, a child in front
# that reads and takes its terminal, a new session without a terminal, and the shell's exit status.
# Each question is typed as "echo B$((n))B; <command>; echo E$((n))E": the shell computes the markers,
# so the echo of a typed line never holds one. The driver prints only the text between the markers,
# with a job notice's pid as PID, so no line depends on prompts, echo or timing.
set -e
python3 -u <<'PY'
import fcntl
import os
import pty
import re
import select
import signal
import struct
import sys
import termios
import time

pid, fd = pty.fork()
if pid == 0:
    # What the launcher left ignored or blocked is not the question.
    for s in signal.valid_signals():
        if s not in (signal.SIGKILL, signal.SIGSTOP):
            try:
                signal.signal(s, signal.SIG_DFL)
            except (OSError, ValueError):
                pass
    signal.pthread_sigmask(signal.SIG_SETMASK, [])
    env = dict(os.environ, PS1="", PS2="", TERM="dumb", HISTFILE="/dev/null")
    os.execvpe("bash", ["bash", "--norc", "--noprofile", "-i"], env)

buf = b""


def fail(kind, pattern):
    if kind == "TIMEOUT":
        print(f"TIMEOUT waiting for {pattern} tail {buf[-300:]!r}")
        os.kill(pid, signal.SIGKILL)
    else:
        print(f"EOF waiting for {pattern}")
    sys.exit(1)


def expect(pattern):
    """Reads until the regular expression matches the text so far, at most 20 s."""
    global buf
    rx = re.compile(pattern.encode())
    end = time.monotonic() + 20
    while True:
        m = rx.search(buf)
        if m:
            return m
        left = end - time.monotonic()
        if left <= 0 or not select.select([fd], [], [], left)[0]:
            fail("TIMEOUT", pattern)
        try:
            data = os.read(fd, 65536)
        except OSError:
            data = b""
        if not data:
            fail("EOF", pattern)
        buf += data


def skip(pattern):
    """Waits for the pattern and drops the text through it."""
    global buf
    end = expect(pattern).end()
    buf = buf[end:]


def typed(line):
    os.write(fd, line.encode() + b"\r")


asked = 0


def ask(label, cmd):
    global asked, buf
    asked += 1
    n = asked
    typed(f"echo B$(({n}))B; {cmd}; echo E$(({n}))E")
    skip(rf"B{n}B\r?\n")
    m = expect(rf"E{n}E")
    text = buf[:m.start()].decode("utf-8", "replace").replace("\r", "").strip()
    buf = buf[m.end():]
    print(f"{label}: " + re.sub(r"\[(\d+)\] \d+", r"[\1] PID", text))


typed("stty -echo; set +o history; bind 'set enable-bracketed-paste off' 2>/dev/null; echo READY$((1))")
skip("READY1")

ask("the shell's input", "tty > /dev/null && echo a-tty")
ask("the terminal's foreground group",
    '[ "$(ps -o tpgid= -p $$)" = "$(ps -o pgid= -p $$)" ] && echo shell-in-front')
ask("a job in the background", "sleep 60 & echo started")
ask("jobs", "jobs | tr -s ' '")
ask("kill %1", "kill %1; wait %1; echo status $?")

typed("sleep 60")
time.sleep(0.5)
os.write(fd, b"\x1a")
skip("Stopped")
typed("st=$?")
ask("the status of a job that ^Z stopped", "echo $st")
ask("jobs after ^Z", "jobs | tr -s ' '")
ask("bg", "bg %1 > /dev/null; sleep 0.2; jobs -l | awk '{ print $3 }'")

typed("fg %1 > /dev/null")
time.sleep(0.5)
os.write(fd, b"\x03")
time.sleep(0.2)
typed("st=$?")
ask("^C of the job in front, then its jobs", "echo $st; jobs | wc -l")

ask("a subshell that traps INT", "( trap 'echo got-INT' INT; kill -INT $BASHPID; sleep 0.1 )")

fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
ask("stty size after TIOCSWINSZ", "stty size")
ask("SIGWINCH to the shell", "trap 'echo winch' WINCH; kill -WINCH $$; sleep 0.1; trap - WINCH")
ask("canonical mode, then raw",
    "stty -a | grep -oE -- '-?icanon' | head -n 1; stty raw; stty -a | grep -oE -- '-?icanon' | head -n 1; "
    "stty sane -echo")
ask("read -n 3", "read -t 2 -n 3 x <<< abcdef; echo $x")
ask("a child in front reads its terminal",
    "python3 -c 'import os; print(os.isatty(0), os.ttyname(0).startswith(\"/dev/pts/\"), "
    "os.tcgetpgrp(0) == os.getpgrp())'")
ask("a child takes the terminal",
    "python3 -c 'import os, signal; signal.signal(signal.SIGTTOU, signal.SIG_IGN); "
    "os.tcsetpgrp(0, os.getpgrp()); print(\"tcsetpgrp: ok\")'")
ask("a new session", "setsid -w sh -c '( exec 3</dev/tty ) 2>/dev/null && echo has-ctty || echo no-ctty'")

typed("exit 7")
end = time.monotonic() + 20
while True:
    left = end - time.monotonic()
    if left <= 0 or not select.select([fd], [], [], left)[0]:
        fail("TIMEOUT", "the exit of bash")
    try:
        data = os.read(fd, 65536)
    except OSError:
        break
    if not data:
        break
    buf += data
_, status = os.waitpid(pid, 0)
print("exit of the shell:", os.waitstatus_to_exitcode(status))
PY
