#!/bin/bash
# The NFS and FUSE servers of the group nas, in the guest.
#
#   nas.sh start nfs-cached|nfs-uncached|fuse big|tree|none|wfile|wtree
#   nas.sh stop
#
# Each nas case's setup starts one server over /work/nas-src and mounts it (NFS at /work/nas, FUSE
# at /work/fuse); its cleanup stops everything, so no other case runs beside a server. The servers
# are rclone's, from /opt/bench/nas-tools beside this script. Any failed step (the data, the copy,
# the server, the mount, the warm pass, the stop) ends the script non-zero, so the case's setup
# fails instead of measuring a broken volume: exit 1 when the mount point is not mounted, 2 on a bad
# argument, else the failed step's status.
set -euo pipefail
export LC_ALL=C
TOOLS=$(cd "$(dirname "$0")" && pwd)
export PATH="$TOOLS:$PATH"
SRC=/work/nas-src CACHE=/work/nas-cache PORT=20490

stop() {
  for m in /work/fuse /work/nas; do
    if mountpoint -q "$m"; then
      umount "$m" 2> /dev/null || fusermount3 -u "$m" 2> /dev/null || umount -l "$m"
    fi
  done
  for f in /work/nas-*.pid; do
    [ -e "$f" ] || continue
    pid=$(cat "$f")
    kill "$pid" 2> /dev/null || true
    for _ in $(seq 50); do kill -0 "$pid" 2> /dev/null || break; sleep 0.1; done
    kill -9 "$pid" 2> /dev/null || true
    rm -f "$f"
  done
  rm -rf /work/nas-src /work/nas-cache /work/nas /work/fuse /work/nas-gen /work/nas-tree.tar
}

wait_for() { # wait_for SECONDS COMMAND...
  local deadline=$((SECONDS + $1))
  shift
  until "$@" 2> /dev/null; do
    ((SECONDS < deadline)) || return 1
    sleep 0.1
  done
}

data() {
  case "$1" in
    big) head -c 268435456 /dev/zero > "$SRC/big" ;;
    tree) cp -a /usr/lib/python3.12 "$SRC/tree" ;;
    none) ;;
    wfile) head -c 67108864 /dev/zero > "$SRC/wfile" ;;
    wtree)
      # 300 files in d0..d14/f0..f19; file f of directory d holds 4096 * (1 + (20d + f) mod 4)
      # bytes: the 32-byte binary SHA-256 digest of the text "<d>-<f>", repeated and cut to size;
      # tarred for the case to unpack.
      python3 - << 'PY'
import hashlib
import os

for d in range(15):
    os.makedirs("/work/nas-gen/d%d" % d, exist_ok=True)
    for f in range(20):
        size = 4096 * (1 + (20 * d + f) % 4)
        digest = hashlib.sha256(("%d-%d" % (d, f)).encode()).digest()
        with open("/work/nas-gen/d%d/f%d" % (d, f), "wb") as out:
            out.write((digest * (size // len(digest) + 1))[:size])
PY
      tar -C /work/nas-gen -cf /work/nas-tree.tar .
      ;;
    *) echo "nas.sh: no data kind $1" >&2; exit 2 ;;
  esac
}

start() {
  local server=$1 kind=$2 point opts
  case "$server" in nfs-cached | nfs-uncached | fuse) ;; *) echo "nas.sh: no server $server" >&2; exit 2 ;; esac
  stop
  mkdir -p "$SRC" "$CACHE"
  data "$kind"
  # The server's log lies in the cache directory, which stop removes; one pid file.
  if [ "$server" = fuse ]; then
    point=/work/fuse
    mkdir -p "$point"
    rclone mount "$SRC" "$point" --allow-other --vfs-cache-mode writes --cache-dir "$CACHE" \
      --log-file "$CACHE/log" < /dev/null > /dev/null 2>&1 &
    echo $! > /work/nas-server.pid
    wait_for 10 mountpoint -q "$point"
  else
    point=/work/nas
    mkdir -p "$point"
    rclone serve nfs "$SRC" --addr "127.0.0.1:$PORT" --vfs-cache-mode full --cache-dir "$CACHE" \
      --log-file "$CACHE/log" < /dev/null > /dev/null 2>&1 &
    echo $! > /work/nas-server.pid
    wait_for 10 bash -c "echo > /dev/tcp/127.0.0.1/$PORT"
    if [ "$server" = nfs-cached ]; then
      opts="ro,acregmin=3,acregmax=60,acdirmin=30,acdirmax=60,lookupcache=all,nocto"
    else
      opts="sync,noac,lookupcache=none"
    fi
    mount -t nfs -o "$opts,addr=127.0.0.1,vers=3,proto=tcp,port=$PORT,mountaddr=127.0.0.1,mountvers=3,mountproto=tcp,mountport=$PORT,noacl,hard,nolock" \
      127.0.0.1:/ "$point"
  fi
  if ! mountpoint -q "$point"; then
    echo "nas.sh: $point is not mounted" >&2
    exit 1
  fi
  # One warm pass: read big once, or walk the names of the mount's files (no file is read: each
  # uncached read costs the server milliseconds that every arm's first pass would pay alike).
  case "$kind" in
    big) cat "$point/big" > /dev/null ;;
    tree) find "$point" -type f > /dev/null ;;
  esac
  return 0
}

case "${1:-}" in
  stop) stop ;;
  start) (($# == 3)) || { echo "usage: nas.sh start nfs-cached|nfs-uncached|fuse big|tree|none|wfile|wtree" >&2; exit 2; }
    start "$2" "$3" ;;
  *) echo "usage: nas.sh start SERVER DATA | nas.sh stop" >&2; exit 2 ;;
esac
