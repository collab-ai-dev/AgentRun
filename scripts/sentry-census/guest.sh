#!/bin/bash
# Process 1 of the census guest, after the initramfs switched into the root: set the guest up, run
# every workload in each of its modes and rounds, sample the sentry while it runs, write the results
# disk, power off.
#
# /sentry holds what the host staged: params (shell assignments; LOCK_ORDER and ONE_USER are yes or
# no), w/ (the workloads and their C sources), the sentry, the optional fuzzer and OCI runtime, nas/
# (rclone and fusermount3) and sentry-binds.sh. The results disk (/dev/vdb, at /res) gets meta,
# results.tsv and out/: each run's output, its usage samples, the .observe file of a remote-files
# workload and the identity of a one-user sentry. The console gets === START, === RESULT, === AGAIN,
# === SKIP, === IDENTITY, "=== the ..." for a setup step that failed, and GUEST_DONE.
#
# This is process 1: nothing here may end the shell before the power-off.

export PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
export LANG=C.UTF-8
umask 022

WORKLOADS="" MODES=native,sentry ROUNDS=1 WORKLOAD_SECONDS=900 LOCK_ORDER=no FUZZ_SECONDS=120 FUZZ_SEED=""
PROXY="" NO_PROXY_HOSTS="" ONE_USER=no NAS_TOOLS="" SENTRY_MD5=""
# shellcheck disable=SC1091
. /sentry/params

SENTRY_BIN=/sentry/agentrun-sentry
NAS_BIN=/sentry/nas
CTL=/srv/nas-ctl
SOCK=$CTL/control.sock
OUT=/res/out
SLEEP_FIFO=/sentry/sleep.fifo

now() { date -u +%Y-%m-%dT%H:%M:%SZ; }
say() { echo "$*"; }

# ---------------------------------------------------------------- the guest

mount -t proc proc /proc 2> /dev/null
mount -t sysfs sysfs /sys 2> /dev/null
mount -t devtmpfs devtmpfs /dev 2> /dev/null
mkdir -p /dev/pts /dev/shm
mount -t devpts devpts /dev/pts || say "=== the devpts mount"
mount -t tmpfs -o mode=1777 tmpfs /dev/shm || say "=== the /dev/shm mount"
ln -sfn /proc/self/fd /dev/fd
ln -sfn /proc/self/fd/0 /dev/stdin
ln -sfn /proc/self/fd/1 /dev/stdout
ln -sfn /proc/self/fd/2 /dev/stderr
mount -t tmpfs tmpfs /run || say "=== the /run mount"
mkdir -p /run/sshd /run/sentry-root
mount -t tmpfs -o mode=1777 tmpfs /tmp || say "=== the /tmp mount"
chmod 1777 /tmp
mkfifo -m 600 "$SLEEP_FIFO"
echo 1 > /proc/sys/kernel/sysrq
hostname census
# The exported image's /etc/hosts is empty: without these names `localhost` resolves nowhere.
printf '127.0.0.1\tlocalhost\tcensus\n::1\tlocalhost\tip6-localhost\tip6-loopback\n' > /etc/hosts
mkdir -p /srv

ip link set lo up
for _ in $(seq 50); do
  [ -e /sys/class/net/eth0 ] && break
  sleep 0.1
done
if ip link set eth0 up && ip addr add 10.0.2.15/24 dev eth0 && ip route add default via 10.0.2.2; then
  echo "nameserver 10.0.2.3" > /etc/resolv.conf
else
  say "=== the network"
fi

export GOPROXY=https://goproxy.cn,direct GOSUMDB=sum.golang.google.cn GOTOOLCHAIN=local
export CENSUS_FUZZ_SECONDS=$FUZZ_SECONDS
[ -z "$FUZZ_SEED" ] || export CENSUS_FUZZ_SEED=$FUZZ_SEED
if [ -n "$PROXY" ]; then
  export http_proxy=$PROXY https_proxy=$PROXY HTTP_PROXY=$PROXY HTTPS_PROXY=$PROXY
  export no_proxy=localhost,127.0.0.1,::1${NO_PROXY_HOSTS:+,$NO_PROXY_HOSTS}
  export NO_PROXY=$no_proxy
fi
[ "$LOCK_ORDER" != yes ] || export AGENTRUN_SENTRY_LOCK_ORDER_LOG=/res/lock-order.log

/usr/sbin/sshd || say "=== sshd"

mkdir -p /res
if ! mount /dev/vdb /res; then
  say "=== the results disk"
  echo o > /proc/sysrq-trigger
  sleep 30
fi
# A workload of user 1000 writes beside its output.
mkdir -p "$OUT" && chmod 0777 "$OUT"
md5=$(md5sum "$SENTRY_BIN" 2> /dev/null | cut -d' ' -f1)
proxy=no
[ -z "$PROXY" ] || proxy=yes
one_user=no
[ "$ONE_USER" != yes ] || one_user=yes
{
  echo "kernel $(uname -r)"
  echo "sentry_md5 ${md5:-$SENTRY_MD5}"
  echo "workloads $WORKLOADS"
  echo "modes $MODES"
  echo "rounds $ROUNDS"
  # Never the proxy's address: it is a private value of the host.
  echo "proxy $proxy"
  echo "no_proxy ${NO_PROXY_HOSTS:-none}"
  echo "cpus $(nproc)"
  echo "one_user $one_user"
  echo "fuzz_seconds $FUZZ_SECONDS"
  echo "fuzz_seed ${FUZZ_SEED:--}"
  echo "workload_seconds $WORKLOAD_SECONDS"
  echo "nas_tools ${NAS_TOOLS:--}"
  echo "lock_order $LOCK_ORDER"
  echo "started $(now)"
} > /res/meta
: > /res/results.tsv
say guest-ready

# The sentry's command up to its user options: the confinement and the four standard view mounts.
# shellcheck disable=SC1091
. /sentry/sentry-binds.sh
# shellcheck disable=SC2207
SENTRY=("$SENTRY_BIN" --confine /run/sentry-root $(sentry_binds "$SENTRY_BIN" / /tmp /run /dev/shm))

header() { sed -n "s/^# census: .*\b$2=\([^ ]*\).*/\1/p" "$1" | head -1; }

# ---------------------------------------------------------------- the sampler
# Polls every 0.2 s, and every tenth poll writes a sample of mark "-". When /tmp/census-mark holds a
# new value it waits 3 s without polling (the sentry's idle threads end after 2), writes a sample
# under that mark and acknowledges it in /tmp/census-ack (through a new file and a rename). A sample
# is: mark, the sentry's processes (first argument the sentry's path), their descriptors, threads
# and resident KiB, the guest's MemAvailable KiB, and with a cgroup its held KiB. With --one-user
# it looks for the serving sentry until it first finds one and writes its identity.

PIDS=()
sentry_pids() {
  PIDS=()
  local d first
  for d in /proc/[0-9]*; do
    first=""
    IFS= read -r -d '' first 2> /dev/null < "$d/cmdline"
    [ "$first" = "$SENTRY_BIN" ] && PIDS+=("${d#/proc/}")
  done
}

sample() { # sample MARK USAGE CG
  local mark=$1 usage=$2 cg=$3 procs=0 fds=0 threads=0 rss=0 avail=0 held="" p k v rest
  local cur=0 file=0 shmem=0 slab=0 ok
  local -a f
  sentry_pids
  for p in "${PIDS[@]}"; do
    ok=0
    while read -r k v rest; do
      case $k in
        Threads:) threads=$((threads + v)) ok=1 ;;
        VmRSS:) rss=$((rss + v)) ;;
      esac
    done 2> /dev/null < "/proc/$p/status"
    ((ok)) || continue
    procs=$((procs + 1))
    f=("/proc/$p/fd/"*)
    fds=$((fds + ${#f[@]}))
  done
  while read -r k v rest; do
    [ "$k" = MemAvailable: ] && { avail=$v; break; }
  done < /proc/meminfo
  if [ -n "$cg" ] && read -r cur 2> /dev/null < "$cg/memory.current"; then
    while read -r k v; do
      case $k in
        file) file=$v ;;
        shmem) shmem=$v ;;
        slab_reclaimable) slab=$v ;;
      esac
    done 2> /dev/null < "$cg/memory.stat"
    held=$(((cur - file + shmem - slab) / 1024))
  fi
  if [ -n "$held" ]; then
    printf '%s\t%d\t%d\t%d\t%d\t%d\t%d\n' "$mark" "$procs" "$fds" "$threads" "$rss" "$avail" "$held" >> "$usage"
  else
    printf '%s\t%d\t%d\t%d\t%d\t%d\n' "$mark" "$procs" "$fds" "$threads" "$rss" "$avail" >> "$usage"
  fi
}

identity() { # identity FILE: 0 when a serving sentry was found and its identity written
  local file=$1 p k broker ppid line want found seen=0 verdict
  local -a args lines
  local -A serving=()
  sentry_pids
  for p in "${PIDS[@]}"; do
    mapfile -d '' -t args 2> /dev/null < "/proc/$p/cmdline" || continue
    broker=0
    for k in "${args[@]}"; do [ "$k" = --netns-broker ] && broker=1; done
    ((broker)) || serving[$p]=1
  done
  # A serving sentry is a sentry (not the maker of network namespaces) whose parent is one too.
  # Each one found overwrites the file: the last one wins.
  for p in "${PIDS[@]}"; do
    [ -n "${serving[$p]:-}" ] || continue
    ppid="" lines=()
    while IFS= read -r line; do
      case $line in
        PPid:*) ppid=${line#PPid:} ppid=${ppid//[[:space:]]/} ;;
        Uid:* | Gid:* | CapInh:* | CapPrm:* | CapEff:* | CapBnd:* | CapAmb:* | NoNewPrivs:*) lines+=("$line") ;;
      esac
    done 2> /dev/null < "/proc/$p/status"
    [ -n "$ppid" ] && [ -n "${serving[$ppid]:-}" ] && ((${#lines[@]})) || continue
    verdict=ok
    for want in $'Uid:\t1000\t1000\t1000\t1000' $'Gid:\t1000\t1000\t1000\t1000' \
      $'CapInh:\t0000000000000000' $'CapPrm:\t0000000000000000' $'CapEff:\t0000000000000000' \
      $'CapBnd:\t0000000000000000' $'CapAmb:\t0000000000000000' $'NoNewPrivs:\t1'; do
      found=0
      for line in "${lines[@]}"; do [ "$line" = "$want" ] && { found=1; break; }; done
      ((found)) || verdict=bad
    done
    printf '%s\n' "${lines[@]}" "$verdict" > "$file"
    seen=1
  done
  ((seen))
}

sampler() { # sampler USAGE CG IDENTITY_FILE_OR_EMPTY
  local usage=$1 cg=$2 ident=$3 stop=0 polls=0 m="" last="" sl
  trap 'stop=1' TERM
  exec {sl}<> "$SLEEP_FIFO"
  : > "$usage"
  while ((!stop)); do
    read -r -t 0.2 -u "$sl" _
    ((stop)) && break
    polls=$((polls + 1))
    if [ -n "$ident" ] && identity "$ident"; then ident=""; fi
    m=""
    read -r m 2> /dev/null < /tmp/census-mark
    if [ -n "$m" ] && [ "$m" != "$last" ]; then
      read -r -t 3 -u "$sl" _
      ((stop)) && break
      sample "$m" "$usage" "$cg"
      printf '%s\n' "$m" > /tmp/census-ack.new && mv -f /tmp/census-ack.new /tmp/census-ack
      last=$m
    fi
    ((polls % 10 == 0)) && sample - "$usage" "$cg"
  done
}

# ---------------------------------------------------------------- the steady run's cgroup

CENSUS_CG="" CG_MOUNTED=no
cg_start() { # cg_start NAME
  CENSUS_CG="" CG_MOUNTED=no
  if [ ! -e /sys/fs/cgroup/cgroup.controllers ]; then
    mount -t cgroup2 cgroup2 /sys/fs/cgroup || { say "=== the cgroup2 mount"; return 1; }
    CG_MOUNTED=yes
  fi
  echo +memory > /sys/fs/cgroup/cgroup.subtree_control 2> /dev/null
  # A plain mkdir: a cgroup left from an earlier run is not reused, and the run has no held column,
  # which the steady check refuses.
  mkdir "/sys/fs/cgroup/$1" 2> /dev/null || { say "=== the cgroup $1"; return 1; }
  CENSUS_CG=/sys/fs/cgroup/$1
}
cg_end() {
  local p
  if [ -n "$CENSUS_CG" ]; then
    echo 1 > "$CENSUS_CG/cgroup.kill" 2> /dev/null
    for _ in $(seq 50); do
      p=""
      read -r p 2> /dev/null < "$CENSUS_CG/cgroup.procs"
      [ -z "$p" ] && break
      sleep 0.1
    done
    rmdir "$CENSUS_CG" 2> /dev/null || say "=== the cgroup $CENSUS_CG stays"
  fi
  [ "$CG_MOUNTED" = no ] || umount /sys/fs/cgroup 2> /dev/null
  CENSUS_CG="" CG_MOUNTED=no
}

# ---------------------------------------------------------------- binds=matrix

MATRIX_ARGS=()
MATRIX_ROWS="r:r x:x s:s d:d a:- b:-"
matrix_start() { # matrix_start MODE
  local mode=$1 row x f o
  MATRIX_ARGS=()
  mkdir -p /srv/vm-src /srv/vm
  if ! mount -t tmpfs tmpfs /srv/vm-src; then say "=== the matrix's source"; return 1; fi
  mknod -m 666 /srv/vm-src/dev c 1 3 || say "=== the matrix's source"
  chmod 666 /srv/vm-src/dev 2> /dev/null
  for row in $MATRIX_ROWS; do
    x=${row%%:*} f=${row#*:}
    mkdir -p "/srv/vm/l$x"
    if [ "$mode" = sentry ]; then
      MATRIX_ARGS+=(--bind-flags "$f" --bind /srv/vm-src "/srv/vm/l$x")
      continue
    fi
    o=rw,exec,suid,dev
    case $f in
      r) o=ro,exec,suid,dev ;;
      x) o=rw,noexec,suid,dev ;;
      s) o=rw,exec,nosuid,dev ;;
      d) o=rw,exec,suid,nodev ;;
    esac
    { mount --bind /srv/vm-src "/srv/vm/l$x" && mount -o "remount,bind,$o" "/srv/vm/l$x"; } ||
      say "=== the matrix's bind l$x"
  done
}
matrix_end() {
  local row x
  for row in $MATRIX_ROWS; do
    x=${row%%:*}
    if mountpoint -q "/srv/vm/l$x"; then umount "/srv/vm/l$x"; fi
  done
  if mountpoint -q /srv/vm-src; then umount /srv/vm-src; fi
  MATRIX_ARGS=()
}

# ---------------------------------------------------------------- binds=nas and binds=overlay
# A request is an empty file a workload makes in /tmp (a view mount of every sentry run, so the
# workload inside and the watcher outside see the same files). The sentry's run serves its control
# channel on a socket of a root-only directory, which the listen helper hands it as descriptor 9;
# the count helper reads the sentry's exits for system calls over it.

NAS_ARGS=() NAS_WRAP=() NFS_PID="" FUSE_PID="" WATCH_PID="" SERVICE=""

pattern_file() { # pattern_file PATH SIZE: byte i is i * 7 mod 251
  python3 -c '
import sys
period = bytes(i * 7 % 251 for i in range(251))
size = int(sys.argv[2])
with open(sys.argv[1], "wb") as f:
    f.write((period * (size // 251 + 1))[:size])
' "$1" "$2"
}

write_helpers() {
  cat > "$CTL/listen.py" <<'PY'
"""listen.py SOCKET FD COMMAND...: a listening Unix stream socket at FD, then COMMAND in our place."""
import os
import socket
import sys

path, number, argv = sys.argv[1], int(sys.argv[2]), sys.argv[3:]
try:
    os.unlink(path)
except FileNotFoundError:
    pass
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.bind(path)
s.listen(8)
if s.fileno() == number:
    os.set_inheritable(number, True)
else:
    os.dup2(s.fileno(), number, inheritable=True)
    s.close()
os.execvp(argv[0], argv)
PY
  cat > "$CTL/count.py" <<'PY'
"""count.py SOCKET: the sentry's exits for system calls, summed over its metrics."""
import socket
import struct
import sys

HELLO, HELLO_REPLY, METRICS, METRICS_REPLY = 1, 101, 6, 106
NAME = "agentrun_sentry_exits_total"


class Closed(Exception):
    pass


def exact(s, n):
    data = b""
    while len(data) < n:
        chunk = s.recv(n - len(data))
        if not chunk:
            raise Closed()
        data += chunk
    return data


def frame(s):
    """(request id, kind or None, payload) of the next frame."""
    length, rid = struct.unpack("<II", exact(s, 8))
    if length < 4:
        raise Closed()
    if length == 4:
        return rid, None, b""
    kind = exact(s, 1)[0]
    return rid, kind, exact(s, length - 5)


def send(s, rid, kind, payload=b""):
    s.sendall(struct.pack("<IIB", 4 + 1 + len(payload), rid, kind) + payload)


class Reader:
    def __init__(self, data):
        self.data, self.at = data, 0

    def take(self, n):
        if self.at + n > len(self.data):
            raise ValueError("a short reply")
        out = self.data[self.at:self.at + n]
        self.at += n
        return out

    def u8(self):
        return self.take(1)[0]

    def u32(self):
        return struct.unpack("<I", self.take(4))[0]

    def u64(self):
        return struct.unpack("<Q", self.take(8))[0]

    def text(self):
        return self.take(self.u32()).decode("utf-8", "replace")


def hello(path, version):
    """A connection whose Hello the sentry took, or None."""
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.settimeout(5)
    try:
        s.connect(path)
        send(s, 1, HELLO, struct.pack("<I", version))
        while True:
            rid, kind, _ = frame(s)
            if rid != 1:
                continue
            if kind == HELLO_REPLY:
                return s
            break
    except (Closed, OSError):
        pass
    s.close()
    return None


def main(path):
    kept = path + ".version"
    order = []
    try:
        with open(kept) as f:
            order.append(int(f.read().strip()))
    except (OSError, ValueError):
        pass
    order += [v for v in range(1, 65) if v not in order]
    s = None
    for version in order:
        s = hello(path, version)
        if s is not None:
            with open(kept, "w") as f:
                f.write("%d\n" % version)
            break
    if s is None:
        print("no version of 1 to 64 took the hello")
        return 1
    send(s, 2, METRICS)
    while True:
        rid, kind, payload = frame(s)
        if rid == 2:
            break
    if kind != METRICS_REPLY:
        print("metrics answered kind %s" % kind)
        return 1
    r = Reader(payload)
    total = 0
    for _ in range(r.u32()):
        name = r.text()
        r.u8()
        labels = dict((r.text(), r.text()) for _ in range(r.u32()))
        value = r.u64()
        if name == NAME and labels.get("reason") == "syscall":
            total += value
    print(total)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1]))
    except Exception as e:  # the watcher answers with the last line, whatever it is
        print("count failed: %s" % e)
        sys.exit(1)
PY
}

watcher() { # one run's loop: stop and continue requests, then counts, every 20 ms
  local s pid f tag answer
  shopt -s nullglob
  while :; do
    for s in nfs fuse; do
      pid=$NFS_PID
      [ "$s" = fuse ] && pid=$FUSE_PID
      if [ -e "/tmp/nas-stop-$s" ]; then
        rm -f "/tmp/nas-stop-$s"
        [ -n "$pid" ] && kill -STOP "$pid" 2> /dev/null
        : > "/tmp/nas-stopped-$s"
      fi
      if [ -e "/tmp/nas-cont-$s" ]; then
        rm -f "/tmp/nas-cont-$s" "/tmp/nas-stopped-$s"
        [ -n "$pid" ] && kill -CONT "$pid" 2> /dev/null
      fi
    done
    for f in /tmp/nas-count-*; do
      case $f in *.txt | *.new) continue ;; esac
      tag=${f#/tmp/nas-count-}
      if [ -S "$SOCK" ]; then
        answer=$(python3 "$CTL/count.py" "$SOCK" 2>&1 | tail -1)
      else
        answer=native
      fi
      printf '%s\n' "$answer" > "/tmp/nas-count-$tag.new"
      mv -f "/tmp/nas-count-$tag.new" "/tmp/nas-count-$tag.txt"
      rm -f "$f"
    done
    sleep 0.02
  done
}

wait_port() {
  for _ in $(seq 100); do
    (exec 3<> /dev/tcp/127.0.0.1/20490) 2> /dev/null && return 0
    sleep 0.1
  done
  return 1
}

nas_start() { # nas_start MODE: the NFS server and its mount, the FUSE daemon, the watcher
  local mode=$1 name
  SERVICE="" NFS_PID="" FUSE_PID="" WATCH_PID=""
  [ -n "$NAS_TOOLS" ] && [ -x "$NAS_BIN/rclone" ] || return 0
  rm -f /tmp/nas-*
  rm -rf "$CTL"
  mkdir -m 0700 "$CTL"
  SERVICE=nas
  mkdir -p /srv/nas-work /srv/nas /srv/fuse
  mount -t tmpfs -o size=1536m tmpfs /srv/nas-work || { say "=== the NAS tmpfs"; return 1; }
  for name in nas fuse; do
    mkdir -p "/srv/nas-work/$name-src" "/srv/nas-work/$name-cache"
    pattern_file "/srv/nas-work/$name-src/big" 67108864
    cp "/srv/nas-work/$name-src/big" "/srv/nas-work/$name-src/cold"
    head -c 8192 /dev/zero | tr '\0' a > "/srv/nas-work/$name-src/grow"
    chmod 0777 "/srv/nas-work/$name-src"
    chmod 0666 "/srv/nas-work/$name-src/big" "/srv/nas-work/$name-src/cold" "/srv/nas-work/$name-src/grow"
  done
  "$NAS_BIN/rclone" serve nfs /srv/nas-work/nas-src --addr 127.0.0.1:20490 --vfs-cache-mode full \
    --cache-dir /srv/nas-work/nas-cache --log-file /srv/nas-work/nfs.log < /dev/null > /dev/null 2>&1 &
  NFS_PID=$!
  wait_port || say "=== the NFS server"
  mount -t nfs -o sync,addr=127.0.0.1,vers=3,proto=tcp,port=20490,mountaddr=127.0.0.1,mountvers=3,mountproto=tcp,mountport=20490,noac,lookupcache=none,noacl,hard,nolock \
    127.0.0.1:/ /srv/nas || say "=== the NFS mount"
  PATH=$NAS_BIN:$PATH "$NAS_BIN/rclone" mount /srv/nas-work/fuse-src /srv/fuse --allow-other \
    --vfs-cache-mode writes --cache-dir /srv/nas-work/fuse-cache --log-file /srv/nas-work/fuse.log \
    < /dev/null > /dev/null 2>&1 &
  FUSE_PID=$!
  for _ in $(seq 100); do
    mountpoint -q /srv/fuse && break
    sleep 0.1
  done
  if ! mountpoint -q /srv/nas || ! mountpoint -q /srv/fuse; then
    say "=== the NAS mounts"
    return 1
  fi
  write_helpers
  watcher < /dev/null > /dev/null 2>&1 &
  WATCH_PID=$!
  if [ "$mode" = sentry ]; then
    NAS_ARGS=(--bind /srv/nas /srv/nas --bind /srv/fuse /srv/fuse --control-fd 9)
    NAS_WRAP=(python3 "$CTL/listen.py" "$SOCK" 9)
  fi
  : > /tmp/nas-ready
}

overlay_start() { # overlay_start MODE
  local mode=$1 f
  SERVICE="" NFS_PID="" FUSE_PID="" WATCH_PID=""
  rm -f /tmp/nas-* /tmp/ovl-ready
  rm -rf "$CTL" /srv/ovl-lower
  mkdir -m 0700 "$CTL"
  SERVICE=overlay
  mkdir -p /srv/ovl-lower /srv/ovl-rw /srv/ovl
  pattern_file /srv/ovl-lower/big 16777216
  for f in grow gone cut; do head -c 8192 /dev/zero | tr '\0' a > "/srv/ovl-lower/$f"; done
  chmod 0755 /srv/ovl-lower
  chmod 0666 /srv/ovl-lower/big /srv/ovl-lower/grow /srv/ovl-lower/gone /srv/ovl-lower/cut
  mount -t tmpfs -o size=256m tmpfs /srv/ovl-rw || { say "=== the overlay's tmpfs"; return 1; }
  mkdir -m 0777 /srv/ovl-rw/upper
  chmod 0777 /srv/ovl-rw/upper
  mkdir /srv/ovl-rw/work
  if ! mount -t overlay overlay -o lowerdir=/srv/ovl-lower,upperdir=/srv/ovl-rw/upper,workdir=/srv/ovl-rw/work /srv/ovl; then
    say "=== the overlay mount"
    umount /srv/ovl-rw
    return 1
  fi
  write_helpers
  watcher < /dev/null > /dev/null 2>&1 &
  WATCH_PID=$!
  if [ "$mode" = sentry ]; then
    NAS_ARGS=(--bind /srv/ovl /srv/ovl --control-fd 9)
    NAS_WRAP=(python3 "$CTL/listen.py" "$SOCK" 9)
  fi
  : > /tmp/ovl-ready
}

lazy_umount() { mountpoint -q "$1" || return 0; umount "$1" 2> /dev/null || umount -l "$1"; }

service_end() { # service_end NAME MODE ROUND: copy the .observe file, then take the service down
  local p
  [ ! -e /tmp/nas-observe ] || cp /tmp/nas-observe "$OUT/$1.$2.$3.observe"
  if [ -n "$WATCH_PID" ]; then kill "$WATCH_PID" 2> /dev/null; wait "$WATCH_PID" 2> /dev/null; fi
  case $SERVICE in
    nas)
      for p in $NFS_PID $FUSE_PID; do kill -CONT "$p" 2> /dev/null; done
      lazy_umount /srv/fuse
      lazy_umount /srv/nas
      for p in $NFS_PID $FUSE_PID; do kill -TERM "$p" 2> /dev/null; wait "$p" 2> /dev/null; done
      lazy_umount /srv/nas-work
      ;;
    overlay)
      lazy_umount /srv/ovl
      lazy_umount /srv/ovl-rw
      rm -rf /srv/ovl-lower /tmp/ovl-ready
      ;;
  esac
  [ -z "$SERVICE" ] || rm -rf /tmp/nas-* "$CTL"
  SERVICE="" NFS_PID="" FUSE_PID="" WATCH_PID="" NAS_ARGS=() NAS_WRAP=()
}

# ---------------------------------------------------------------- one run

print_failure() { # each line cut to 200 characters
  local out=$1 n
  n=$(wc -l < "$out")
  if ((n <= 40)); then
    cut -c1-200 "$out"
  else
    head -30 "$out" | cut -c1-200
    echo "... ($((n - 40)) lines)"
    tail -10 "$out" | cut -c1-200
  fi
}

run_one() { # run_one NAME MODE ROUND USER COMPARE STEADY BINDS
  local name=$1 mode=$2 round=$3 user=$4 compare=$5 steady=$6 binds=$7
  local script=/sentry/w/$name.sh out=$OUT/$name.$mode.$round.out usage=$OUT/$name.$mode.$round.usage
  local ident="" uid=1000 gid=1000 home=/home/user who=user limit=$WORKLOAD_SECONDS rc t0 t1 ms sampler_pid m
  local -a who_args
  if [ "$user" = root ]; then uid=0 gid=0 home=/root who=root; fi
  if [ "$ONE_USER" = yes ]; then who_args=(--tenant-user "$uid:$gid"); else who_args=(--uid "$uid" --gid "$gid"); fi
  [ "$ONE_USER" = yes ] && [ "$mode" = sentry ] && ident=$OUT/$name.sentry.$round.identity
  [ -z "$ident" ] || rm -f "$ident"

  rm -rf /srv/repo.git
  git init -q --bare /srv/repo.git && chown -R 1000:1000 /srv/repo.git
  rm -f /tmp/census-mark /tmp/census-ack
  say "=== START $name $mode $round $(now)"

  [ "$steady" = steady ] && cg_start "census-$name.$mode.$round"
  case $binds in
    matrix) matrix_start "$mode" ;;
    nas) nas_start "$mode" ;;
    overlay) overlay_start "$mode" ;;
  esac
  sampler "$usage" "$CENSUS_CG" "$ident" < /dev/null > /dev/null 2>&1 &
  sampler_pid=$!

  t0=${EPOCHREALTIME/./}
  case "$mode" in
    native)
      ( { [ -z "$CENSUS_CG" ] || echo "$BASHPID" > "$CENSUS_CG/cgroup.procs"; } && cd "$home" &&
        HOME=$home USER=$who LOGNAME=$who timeout -k 10 "$limit" \
        setpriv --reuid="$uid" --regid="$gid" --clear-groups /bin/bash "$script" < /dev/null > "$out" 2>&1 ) ;;
    sentry)
      ( { [ -z "$CENSUS_CG" ] || echo "$BASHPID" > "$CENSUS_CG/cgroup.procs"; } && cd "$home" &&
        HOME=$home USER=$who LOGNAME=$who timeout -k 10 "$limit" \
        "${NAS_WRAP[@]}" "${SENTRY[@]}" "${MATRIX_ARGS[@]}" "${NAS_ARGS[@]}" "${who_args[@]}" \
        --cwd "$home" --exec /bin/bash "$script" < /dev/null > "$out" 2>&1 ) ;;
  esac
  rc=$?
  t1=${EPOCHREALTIME/./}

  kill -TERM "$sampler_pid" 2> /dev/null
  wait "$sampler_pid" 2> /dev/null
  if [ -n "$ident" ]; then
    if [ ! -s "$ident" ]; then
      say "=== IDENTITY $name: the sentry was not seen"
      rm -f "$ident"
    elif [ "$(tail -1 "$ident")" != ok ]; then
      rc=97
      say "=== IDENTITY $name: $(head -n -1 "$ident" | tr '\t\n' ' ;')"
    fi
  fi
  cg_end
  case $binds in
    matrix) matrix_end ;;
    nas | overlay) service_end "$name" "$mode" "$round" ;;
  esac
  rm -f /tmp/census-mark /tmp/census-ack /tmp/census-ack.new
  # A sentry that made the view's mounts nodev and nosuid in the guest's namespace would leave them
  # so for every later run: the flags are restored after each sentry run.
  if [ "$mode" = sentry ]; then
    for m in / /tmp /run /dev/shm; do
      mount -o remount,bind,dev,suid "$m" 2> /dev/null || say "=== the flags of $m stay"
    done
  fi

  ms=$(((t1 - t0) / 1000))
  printf '%s\t%s\t%s\t%s\t%d.%03d\t%s\t%s\n' "$name" "$mode" "$round" "$rc" $((ms / 1000)) $((ms % 1000)) \
    "$compare" "$steady" >> /res/results.tsv
  say "=== RESULT $name $mode $round rc=$rc $(printf '%d.%03d' $((ms / 1000)) $((ms % 1000)))s"
  ((rc == 0)) || print_failure "$out"
  return "$rc"
}

# ---------------------------------------------------------------- the run

for ((round = 1; round <= ROUNDS; round++)); do
  for name in $WORKLOADS; do
    script=/sentry/w/$name.sh
    if [ ! -f "$script" ]; then
      say "=== the workload $name: no script"
      continue
    fi
    user=$(header "$script" user)
    own=$(header "$script" modes)
    own=${own:-native,sentry}
    compare=$(header "$script" compare)
    compare=${compare:-status}
    steady=$(header "$script" usage)
    steady=${steady:--}
    binds=$(header "$script" binds)
    binds=${binds:--}
    net=$(header "$script" net)
    net=${net:-no}
    if [ "$ONE_USER" = yes ] && [ "$user" = root ]; then
      say "=== SKIP $name: a tenant with no root runs no workload of root"
      continue
    fi
    # The modes of --modes, in its order, that the header allows.
    run_modes=""
    for mode in ${MODES//,/ }; do
      case ",$own," in *",$mode,"*) run_modes="$run_modes $mode" ;; esac
    done
    failed=0
    for mode in $run_modes; do
      run_one "$name" "$mode" "$round" "$user" "$compare" "$steady" "$binds" || failed=1
    done
    if [ "$net" = yes ] && [ "$failed" = 1 ] && [ "$round" = "$ROUNDS" ]; then
      echo "=== AGAIN $name: a run that reaches the network failed; one more round of it"
      for mode in $run_modes; do
        run_one "$name" "$mode" $((ROUNDS + 1)) "$user" "$compare" "$steady" "$binds"
      done
    fi
  done
done

echo "finished $(now)" >> /res/meta
sync
umount /res || { sync; umount -l /res; }
say GUEST_DONE
sync
echo o > /proc/sysrq-trigger
sleep 30
