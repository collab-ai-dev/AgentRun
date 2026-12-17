# census: user=root modes=native
# The sentry's own observability from outside, as a launcher and an operator see it: the JSON log
# on the descriptor that the launcher gives, a dump read through the waiting parent (alone, then
# with the control channel), the records of a refused call and of requests that the sentry refuses
# or takes with no effect by rules of its own, the watchdog's finding of a thread that stays in the
# sentry, and the last words of a sentry that a fault or a panic ends. The calls 0x5e0001 to
# 0x5e0003 are served only by a build with the watchdog probe; a release build refuses them with
# ENOSYS, and the probe then checks that refusal's record and leaves out the fault and the panic.
# Each check prints "<label>: ok" or "<label>: FAIL (<detail>)"; a FAIL makes the status 1.
S=/sentry/agentrun-sentry
d=$(mktemp -d) || exit 2
trap 'kill $(jobs -p) 2>/dev/null; grep -qF " $d/" /proc/self/mountinfo || rm -rf "$d"' EXIT
. /sentry/sentry-binds.sh 2>/dev/null || sentry_binds() { shift; for p in "$@"; do printf '%s ' --bind "$p" "$p"; done; }
B=$(sentry_binds "$S" / /tmp)
st=0
v() { if [ "$2" -eq 0 ]; then echo "$1: ok"; else echo "$1: FAIL ($3)"; st=1; fi; }
# events LOG: the event of each line ("?" when none, "NOT-JSON line <n>" for a line that is not
# JSON); field LOG EVENT NAME: the field of the first record of that event that has it.
cat > "$d/ev.py" <<'PY'
import json, sys
mode, path = sys.argv[1], sys.argv[2]
with open(path, encoding="utf-8", errors="replace") as f:
    lines = f.read().splitlines()
for n, line in enumerate(lines, 1):
    try:
        rec = json.loads(line)
    except ValueError:
        rec = None
        if mode == "events":
            print(f"NOT-JSON line {n}")
            continue
    if not isinstance(rec, dict):
        if mode == "events":
            print("?")
    elif mode == "events":
        print(rec.get("event", "?"))
    elif rec.get("event") == sys.argv[3] and sys.argv[4] in rec:
        print(rec[sys.argv[4]])
        break
PY
ev() { python3 "$d/ev.py" "$@"; }
# Raw calls through ctypes: each argument is "number,arg,..." (decimal or 0x).
RAW='import ctypes, sys
l = ctypes.CDLL(None, use_errno=True)
for a in sys.argv[1:]:
    l.syscall(*[ctypes.c_long(int(x, 0)) for x in a.split(",")])'
# started NAME PID: the waiter's pid file, then at most 100 looks for its first record.
started() {
  echo "$2" >"$d/$1/pid"
  for _ in $(seq 100); do grep -qF '"event":"sentry started"' "$d/$1/log" && return; sleep 0.1; done
}
alive() { local s; read -r _ _ s _ 2>/dev/null <"/proc/$1/stat" && [ "$s" != Z ]; }
# reap PID SECONDS: wait for a background command at most that long, then kill it; its status.
reap() {
  for _ in $(seq $(($2 * 10))); do alive "$1" || break; sleep 0.1; done
  alive "$1" && kill -KILL "$1"
  wait "$1"
}
ended() { for _ in $(seq 100); do grep -qF '"event":"sentry ended"' "$1" && return; sleep 0.1; done; }

echo "== the log and the dump of a running sentry"
mkdir "$d/one"; L=$d/one/log
"$S" --confine "$d/one/root" $B --log-fd 3 --watchdog 4 --exec /bin/sh -c 'sleep 30' 3>"$L" </dev/null >"$d/one/out" 2>&1 &
started one $!
pid=$(cat "$d/one/pid")
sleep 1
ev events "$L" >"$d/one/events"
! grep -q '^NOT-JSON' "$d/one/events"; v "each line is one JSON record" $? "a line is not JSON"
grep -qx start "$d/one/events"; v "a start record" $? "none: $(tr '\n' ' ' <"$d/one/events")"
grep -qx 'sentry started' "$d/one/events"; v "the waiting parent names the sentry" $? "none"
child=$(ev field "$L" "sentry started" pid); id=$(ev field "$L" start build_id)
[ ${#id} -eq 40 ]; v "the start names the build id" $? "${#id} digits"
timeout 60 "$S" --dump "$pid" >"$d/one/dump" 2>&1; rc=$?
v "the dump reads the sentry through its waiting parent" "$rc" "status $rc"
first=$(head -1 "$d/one/dump")
echo "$first" | grep -q "^sentry $child binary .* build-id $id "; v "the dump names the sentry and its build" $? "$first"
n=$(grep -c '^thread ' "$d/one/dump")
[ "$n" -ge 2 ]; v "the dump lists the sentry's threads" $? "$n"
if [ "$st" -ne 0 ]; then
  echo "-- for the failures above: the log's sentry $child, build $id; its tasks and the dump"
  echo $(ls "/proc/$child/task" 2>&1)
  head -40 "$d/one/dump"
fi
grep -Eq '^  (frame|scan) \+0x' "$d/one/dump"; v "the dump gives frames as offsets of the build" $? "none"
! grep '^thread ' "$d/one/dump" | grep -vq 'sentry-tid [0-9]'; v "the dump names each thread by its id in the sentry" $? "a thread without it"
if echo "$first" | grep -qF '(no symbols)'; then v "the dump names frames from the binary's own symbols" 1 "the binary has none"
else grep -q '^  frame +0x[0-9a-f]* [^ ]*+0x' "$d/one/dump"; v "the dump names frames from the binary's own symbols" $? "no frame has a name"; fi
kill -TERM "$pid"; reap "$pid" 10 2>/dev/null

echo "== the dump with the sentry's control channel"
mkdir "$d/ctl"
cat > "$d/launch.py" <<'PY'
import os, socket, sys
d = sys.argv[1]
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.bind(d + "/ctl.sock")
s.listen(8)
s.set_inheritable(True)
S = "/sentry/agentrun-sentry"
os.execv(S, [S, "--confine", d + "/root", *sys.argv[2:], "--log-fd", "3",
             "--control-fd", str(s.fileno()), "--exec", "/bin/sh", "-c", "sleep 30"])
PY
python3 "$d/launch.py" "$d/ctl" $B 3>"$d/ctl/log" </dev/null >"$d/ctl/out" 2>&1 &
started ctl $!
pid=$(cat "$d/ctl/pid")
sleep 1
timeout 60 "$S" --dump "$pid" --dump-control "$d/ctl/ctl.sock" >"$d/ctl/dump" 2>&1; rc=$?
v "the dump asks the sentry's control channel" "$rc" "status $rc: $(head -3 "$d/ctl/dump" | tr '\n' ' ')"
grep -q '^  tenant pid [0-9]* tid [0-9]* sleep ' "$d/ctl/dump"
v "the dump joins a sentry thread to the tenant thread it serves" $? "$(grep -c '^  tenant ' "$d/ctl/dump") tenant lines; $(grep '^thread ' "$d/ctl/dump" | head -3 | tr '\n' ' ')"
kill -TERM "$pid"; reap "$pid" 10 2>/dev/null

echo "== a refused call, and a thread that stays in the sentry"
mkdir "$d/two"; L=$d/two/log
"$S" --confine "$d/two/root" $B --log-fd 3 --watchdog 4 --exec /usr/bin/python3 -c "$RAW" 0x5e0001,9 0x5e0001,0 3>"$L" </dev/null >"$d/two/out" 2>&1 &
started two $!
pid=$(cat "$d/two/pid")
build=release
for _ in $(seq 150); do
  if grep -qF '"event":"thread stuck"' "$L"; then build=probe; break; fi
  grep -qF '"event":"end"' "$L" && break
  sleep 0.1
done
# A dump for a reader of the run; nothing in it is checked.
[ "$build" = probe ] && timeout 60 "$S" --dump "$pid" >"$d/two/dump" 2>&1
# The records are read once the program ended, so "once" covers the whole stay.
reap "$pid" 60 2>/dev/null; ended "$L"
if [ "$build" = probe ]; then
  stuck=$(grep 'thread stuck' "$L")
  grep -q '"event":"thread stuck".*"comm":"python3"' "$L"; v "the watchdog names the stuck thread" $? "$stuck"
  grep -q '"event":"thread stuck".*"call":6160385' "$L"; v "the watchdog names the call that the thread is stuck in" $? "$stuck"
  [ "$(grep -cF '"event":"thread stuck"' "$L")" -eq 1 ]; v "the watchdog logs a stop once" $? "$(grep -c 'thread stuck' "$L")"
  grep -q '"event":"thread stuck".*"args":"0x9,' "$L"; v "the watchdog gives the call's first arguments" $? "$stuck"
  grep -q '"event":"thread stuck".*"host_state":"[RSD]".*"host_call":[0-9]' "$L"
  v "the watchdog gives the guest kernel's view of the sentry thread" $? "$stuck"
else
  echo "the build has no watchdog probe: the call is refused"
  [ "$(grep -c '"event":"refused call".*"nr":6160385' "$L")" -eq 1 ]
  v "a refused call is logged once with its number" $? "$(grep refused "$L")"
fi
[ "$(ev field "$L" "sentry ended" code)" = 0 ]; v "the waiting parent logs the end and its code" $? "$(tail -2 "$L")"

echo "== a request that the sentry refuses by a rule of its own"
mkdir "$d/five"; L=$d/five/log
cat > "$d/five.py" <<'PY'
import ctypes, socket, struct, sys
l = ctypes.CDLL(None, use_errno=True)
L = ctypes.c_long
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
fd = s.fileno()
b = ctypes.create_string_buffer(16)
for _ in range(3):
    l.setsockopt(fd, 1, 26, b, 16)
r = l.syscall(L(29), L(0), L(2 << 20), L(0o5600))
if r >= 0:
    l.syscall(L(31), L(r), L(0), L(0))
ret = ctypes.create_string_buffer(bytes([6, 0, 0, 0, 0, 0, 4, 0]), 8)
struct.pack_into("=H6xQ", b, 0, 1, ctypes.addressof(ret))
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEPORT, 1)
for _ in range(2):
    if l.setsockopt(fd, 1, 51, b, 16) != 0:
        sys.exit("the program that picks a listener was not taken")
PY
"$S" --confine "$d/five/root" $B --log-fd 3 --watchdog 60 --exec /usr/bin/python3 "$d/five.py" 3>"$L" </dev/null >"$d/five/out" 2>&1 &
started five $!
reap "$(cat "$d/five/pid")" 60 2>/dev/null; ended "$L"
refused=$(grep refused "$L")
[ "$(grep -cF '"event":"refused request","what":"socket-filter","nr":54,' "$L")" -eq 1 ]
v "a refused socket filter is logged once with its call" $? "$refused"
[ "$(grep -cF '"event":"refused request","what":"huge-shm","nr":29,' "$L")" -eq 1 ]
v "a refused segment of huge pages is logged with its call" $? "$refused"
grep -q '"event":"refused request".*"pid":[0-9][0-9]*,"errno":92' "$L"; v "the record names the process and the error" $? "$refused"
n=$(grep -cF '"event":"request with no effect","what":"reuseport-filter","nr":54,' "$L")
[ "$n" -eq 1 ]; v "a program that picks a listener is taken, and logged once as of no effect" $? "$n records; $(tail -3 "$d/five/out")"

echo "== the last words of a sentry that a fault ends"
if [ "$build" = probe ]; then
  mkdir "$d/three"; L=$d/three/log
  "$S" --confine "$d/three/root" $B --log-fd 3 --watchdog 60 --exec /usr/bin/python3 -c "$RAW" 0x5e0002 3>"$L" </dev/null >"$d/three/out" 2>&1 &
  started three $!
  reap "$(cat "$d/three/pid")" 60 2>/dev/null; rc=$?; ended "$L"
  [ "$rc" -eq 139 ]; v "the launcher sees the sentry's fault as 128+11" $? "status $rc"
  grep -q '"level":"error","event":"fault".*"signal":11' "$L"; v "the sentry's last words name the fault" $? "$(tail -3 "$L")"
  [ "$(ev field "$L" "sentry ended" signal)" = 11 ]; v "the waiting parent logs the signal that ended the sentry" $? "$(tail -1 "$L")"
  grep -q '"event":"fault frames","frames":"0x[0-9a-f]*,0x' "$L"
  v "the last words give the faulting thread's frames" $? "$(grep -m1 -F 'fault frames' "$L")"
else
  echo "the build has no watchdog probe: no fault to make"
fi
echo "== the record of a panic"
if [ "$build" = probe ]; then
  mkdir "$d/four"; L=$d/four/log
  "$S" --confine "$d/four/root" $B --log-fd 3 --watchdog 60 --exec /usr/bin/python3 -c "$RAW" 0x5e0003 3>"$L" </dev/null >"$d/four/out" 2>&1 &
  started four $!
  reap "$(cat "$d/four/pid")" 60 2>/dev/null; rc=$?; ended "$L"
  [ "$rc" -eq 134 ]; v "the launcher sees the sentry's panic as 128+6" $? "status $rc"
  [ "$(ev field "$L" "sentry ended" code)" = 134 ]; v "the waiting parent logs the panic's status" $? "$(tail -1 "$L")"
  panic=$(grep -m1 -F '"panic"' "$L")
  grep -q '"event":"panic","message":"panicked at [^"]*watchdog probe' "$L"; v "the panic's record names its place and message" $? "$panic"
  grep -q '"event":"panic".*"frames":"0x[0-9a-f]*,0x' "$L"; v "the panic's record gives its thread's frames" $? "$panic"
else
  echo "the build has no watchdog probe: no panic to make"
fi
exit "$st"
