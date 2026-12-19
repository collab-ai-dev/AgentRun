# census: compare=output
# The process tools that scripts and agents call, as user 1000: strace of a shell and its children
# (-f), as a summary (-c), with a fault injected, and an attach to a sibling that Yama refuses (ptrace
# inside the sandbox); ps, pgrep, pkill, kill -0, timeout, nohup, setsid, flock, nice, renice, taskset,
# prlimit, ionice, chrt, the /proc of a child, and pidof. Each line is a verdict or a count, never a
# pid or a time. A step that fails where no test expects it ends the workload (set -e).
set -e
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
cd "$d"
# Waits until a new background process runs its program, so no listing sees the shell's copy of it.
started() { for _ in $(seq 100); do [ "$(tr '\0' ' ' < "/proc/$1/cmdline" 2>/dev/null)" = "$2 " ] && return; sleep 0.05; done; }

echo "== strace"
strace -f -qq -e trace=openat,execve -o tr.txt sh -c 'cat /etc/hostname > /dev/null; ls / > /dev/null'
grep -c 'execve(' tr.txt
grep -c 'openat(.*"/etc/hostname"' tr.txt
strace -c -qq -o sum.txt python3 -c 'import os
for _ in range(10):
    os.getpid()'
grep -qE 'calls|total' sum.txt && echo "strace -c: a summary"
if strace -qq -e inject=openat:error=ENOENT:when=3 -e trace=none cat /etc/hostname > /dev/null 2>&1; then
    echo "inject: no error"
else
    echo "inject: the injected error"
fi
sleep 30 &
s=$!
( timeout 5 strace -qq -p "$s" -e trace=none -o /dev/null 2>&1 | sed -E 's/[0-9]+/N/g'
  echo "strace -p of a sibling: status ${PIPESTATUS[0]}" ) &
sleep 0.5
kill "$s"
wait

echo "== ps and pgrep"
sleep 30 &
a=$!
sleep 31 &
b=$!
started "$a" 'sleep 30'
started "$b" 'sleep 31'
ps -o comm= -p "$a"
ps --ppid $$ -o comm= | grep -cx sleep
pgrep -P $$ -x sleep | wc -l
pgrep -f 'sleep 31' > /dev/null && echo "pgrep -f: found"
pkill -f 'sleep 31'
st=0
wait "$b" || st=$?
echo "pkill: status $st"
kill -0 "$a" && echo "kill -0: alive"
kill "$a"
wait "$a" || true
kill -0 "$a" 2>/dev/null || echo "kill -0 after the end: gone"
ps -o stat= -p $$ | cut -c1
ps -o user=,group= -p $$ | tr -s ' '

echo "== timeout, nohup, setsid"
# The shell's notice of a job that a signal ended names its pid: each run's standard error is dropped.
st=0
{ timeout 0.3 sleep 5; } 2>/dev/null || st=$?
echo "timeout: $st"
st=0
{ timeout -s KILL 0.3 sleep 5; } 2>/dev/null || st=$?
echo "timeout -s KILL: $st"
st=0
{ timeout -k 0.2 0.2 sh -c 'trap "" TERM; sleep 5'; } 2>/dev/null || st=$?
echo "timeout -k: $st"
nohup sh -c 'echo nohup-ok' > nohup.out
cat nohup.out
# shellcheck disable=SC2016  # the new session's shell expands it
setsid -w sh -c '[ "$(ps -o sid= -p $$ | tr -d " ")" = "$$" ] && echo "setsid: a session of its own"'

echo "== flock"
flock lockfile sh -c 'if flock -n lockfile true; then echo "flock -n inside: free"; else echo "flock -n inside: busy"; fi'
( flock -x 9; sleep 0.5 ) 9> lock2 &
sleep 0.1
flock -w 3 lock2 echo "flock -w: waited"
wait

echo "== nice, renice, taskset, prlimit, ionice, chrt"
# shellcheck disable=SC2016  # the niced shell expands it
nice -n 7 sh -c 'ps -o ni= -p $$' | tr -d ' '
sleep 5 &
n=$!
renice -n 4 -p "$n" > /dev/null
ps -o ni= -p "$n" | tr -d ' '
if renice -n 1 -p "$n" > /dev/null 2>&1; then echo "renice lower as a user: allowed"; else echo "renice lower as a user: refused"; fi
kill "$n"
wait "$n" || true
# shellcheck disable=SC2016  # the pinned shell expands it
taskset -c 0 sh -c 'taskset -p $$' | sed 's/.*: //'
taskset -c 0,1 nproc
prlimit --nofile=128:256 sh -c 'ulimit -Sn; ulimit -Hn'
prlimit --pid $$ --nofile | tail -n 1 | awk '{ print $1 }'
# shellcheck disable=SC2016  # the shell of the class expands it
ionice -c 3 sh -c 'ionice -p $$'
# shellcheck disable=SC2016  # the shell of the policy expands it
chrt -o 0 sh -c 'chrt -p $$' | head -n 1 | sed 's/.*: //'
if chrt -f 1 true 2>/dev/null; then echo "SCHED_FIFO as a user: allowed"; else echo "SCHED_FIFO as a user: refused"; fi

echo "== pidof, /proc of a child"
sleep 5 &
p=$!
started "$p" 'sleep 5'
for _ in $(seq 100); do grep -q '^State:.S' "/proc/$p/status" && break; sleep 0.05; done
echo "/proc/<pid>/comm: $(cat "/proc/$p/comm")"
tr '\0' ' ' < "/proc/$p/cmdline"
echo
grep -E '^(State|PPid):' "/proc/$p/status" | tr -s '\t' ' ' | sed "s/^PPid: $$\$/PPid: PARENT/"
[ "$(readlink "/proc/$p/exe")" = "$(readlink -f "$(command -v sleep)")" ] && echo "/proc/<pid>/exe: the binary"
ls "/proc/$p/fd" | wc -l
pidof sleep > /dev/null && echo "pidof: found"
kill "$p"
wait "$p" || true
