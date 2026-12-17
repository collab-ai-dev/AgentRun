# census: compare=output
# The process tools that scripts and agents call, as user 1000: strace of a program, of its children
# (-f) and as a summary (-c), and an attach (-p) to a process that is not strace's child (ptrace inside
# the sandbox; every strace is under a time limit, so a tracer that never returns shows as a status);
# ps, pgrep, pkill, kill -0, timeout, nohup, setsid, flock, nice, renice, taskset, prlimit, ionice,
# chrt, the /proc of a child, and pidof. Each line is a verdict, a count or a status, never a pid or
# a time. No step stops the others.
d=$(mktemp -d); trap 'kill $(jobs -p) 2>/dev/null; wait; rm -rf "$d"' EXIT; cd "$d" || exit 1
s() { echo "== $1"; }
s 'strace of true'; timeout 60 strace -qq -e trace=openat -o t1 /bin/true; echo "rc=$? lines=$(wc -l < t1)"
s 'strace -f of a shell and its children'; timeout 60 strace -f -qq -e trace=execve,exit_group -o t2 sh -c '/bin/true; /bin/echo x >/dev/null; exit 3'
echo "rc=$? execve=$(grep -c 'execve(' t2) exit_group=$(grep -c 'exit_group(' t2)"
s 'strace -c'; timeout 60 strace -c -o t3 ls / >/dev/null; echo "rc=$? total=$(grep -c ' total$' t3)"
s 'strace of a status'; timeout 60 strace -qq -o t4 sh -c 'exit 5'; echo "rc=$?"
s 'strace -p of a process that is not its child'
python3 -c 'import ctypes, time; ctypes.CDLL(None).prctl(0x59616d61, ctypes.c_ulong(-1), 0, 0, 0); print("ready", flush=True); time.sleep(120)' > tracee & tp=$!
for _ in $(seq 100); do [ -s tracee ] && break; sleep 0.1; done
timeout 60 strace -q -p "$tp" -o t5 & sp=$!
for _ in $(seq 100); do [ "$(awk '/^TracerPid:/ {print $2}' /proc/$tp/status 2>/dev/null)" != 0 ] && break; sleep 0.1; done
kill -TERM "$tp"; wait "$sp"; echo "strace rc=$? killed=$(grep -c '+++ killed by SIGTERM +++' t5)"; wait "$tp"; echo "tracee status $?"
s 'ps, pgrep, pkill, kill -0'
(exec -a census-marker sleep 300) & m=$!
for _ in $(seq 100); do [ "$(cat /proc/$m/cmdline 2>/dev/null | tr '\0' ' ')" = "census-marker 300 " ] && break; sleep 0.1; done
echo "ps: $(ps -o stat=,comm=,args= -p "$m")"; echo "ps ppid is the shell: $([ "$(ps -o ppid= -p "$m" | tr -d ' ')" = $$ ] && echo yes)"
echo "pgrep -f: $(pgrep -fc '^census-marker') pgrep -x: $(pgrep -xc -u "$(id -u)" sleep)"
kill -0 "$m"; echo "kill -0 live rc=$?"; pkill -f '^census-marker'; echo "pkill rc=$?"; wait "$m"; echo "marker status $?"
kill -0 "$m" 2>/dev/null; echo "kill -0 gone rc=$?"; pgrep -f '^census-marker'; echo "pgrep gone rc=$?"
s 'timeout'; timeout 1 sleep 10; echo "rc=$?"; timeout -s KILL 1 sleep 10; echo "rc=$?"; timeout 10 true; echo "rc=$?"
s 'nohup and setsid'; nohup sh -c 'kill -HUP $$; echo survived' 2>&1; echo "rc=$?"
setsid -w python3 -c 'import os; print("leader", os.getsid(0) == os.getpid(), "pgrp", os.getpgrp() == os.getpid())'; echo "rc=$?"
s 'flock'; (flock lk sh -c 'touch held; sleep 2') & sleep 0.1
for _ in $(seq 100); do [ -e held ] && break; sleep 0.1; done
flock -n lk true; echo "busy rc=$?"; flock -w 30 lk echo "waited and locked"; echo "rc=$?"; wait
s 'nice and renice'; nice -n 5 nice; sleep 300 & n=$!; renice -n 7 -p "$n" >/dev/null; echo "renice rc=$? ni=$(ps -o ni= -p "$n" | tr -d ' ')"
renice -n 2 -p "$n" >/dev/null 2>&1; echo "lower nice rc=$?"
s 'taskset'; taskset -c 0 python3 -c 'import os; print(sorted(os.sched_getaffinity(0)))'; echo "rc=$?"
taskset -cp 0 "$n" >/dev/null; echo "set rc=$? now $(taskset -cp "$n" | sed 's/.*: //')"
s 'prlimit'; prlimit --nofile=256:512 sh -c 'ulimit -Sn; ulimit -Hn'; prlimit --pid "$n" --nofile=100:200; echo "rc=$?"
prlimit --pid "$n" --nofile --noheadings -o SOFT,HARD
s 'ionice'; ionice -c 3 ionice; ionice -c 2 -n 5 ionice; ionice -c 2 -n 6 -p "$n"; echo "rc=$? $(ionice -p "$n")"
s 'chrt'; chrt -b 0 chrt -p 0 | sed 's/^pid [0-9]*/pid/'; chrt -i 0 chrt -p 0 | sed 's/^pid [0-9]*/pid/'
chrt -f 1 true 2>&1 | sed 's/pid [0-9]*/pid/'; echo "fifo rc=${PIPESTATUS[0]}"
s 'the /proc of a child'; echo "comm: $(cat /proc/$n/comm) state: $(awk '/^State:/ {print $2}' /proc/$n/status)"
echo "ppid is the shell: $([ "$(awk '/^PPid:/ {print $2}' /proc/$n/status)" = $$ ] && echo yes) cmdline: $(tr '\0' ' ' < /proc/$n/cmdline)"
echo "exe: $(readlink /proc/$n/exe) cwd is ours: $([ "$(readlink /proc/$n/cwd)" = "$PWD" ] && echo yes) fds: $(ls /proc/$n/fd | tr '\n' ' ')"
echo "Nice in stat: $(awk '{print $19}' /proc/$n/stat) Cpus_allowed_list: $(awk '/^Cpus_allowed_list:/ {print $2}' /proc/$n/status)"
s 'pidof'; cp /bin/sleep census-sleeper; ./census-sleeper 300 & a=$!; ./census-sleeper 300 & b=$!; sleep 0.5
echo "pidof: $(pidof census-sleeper | wc -w)"; kill "$a" "$b" 2>/dev/null; wait "$a" "$b"; echo "after: $(pidof census-sleeper | wc -w)"
