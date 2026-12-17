#!/bin/bash
# The NFS and FUSE servers of the group nas, in the guest.
#
#   nas.sh start nfs-cached|nfs-uncached|fuse big|tree|none|wfile|wtree
#   nas.sh stop
#
# Each nas case's setup starts one server over /work/nas-src and mounts it (NFS at /work/nas, FUSE
# at /work/fuse); its cleanup stops everything, so no other case runs beside a server. The servers
# are rclone's, from /opt/bench/nas-tools beside this script. Exit 1 when the mount point is not
# mounted, 2 on a bad argument.
set -u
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
    kill "$pid" 2> /dev/null
    for _ in $(seq 50); do kill -0 "$pid" 2> /dev/null || break; sleep 0.1; done
    kill -9 "$pid" 2> /dev/null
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
      # bytes of the SHA-256 of "<d>-<f>" repeated; tarred for the case to unpack.
      mkdir -p /work/nas-gen
      for d in $(seq 0 14); do
        mkdir -p "/work/nas-gen/d$d"
        for f in $(seq 0 19); do
          size=$((4096 * (1 + (20 * d + f) % 4)))
          sum=$(printf '%s' "$d-$f" | sha256sum | cut -d' ' -f1)
          yes "$sum" | tr -d '\n' | head -c "$size" > "/work/nas-gen/d$d/f$f"
        done
      done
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
  if [ "$server" = fuse ]; then
    point=/work/fuse
    mkdir -p "$point"
    rclone mount "$SRC" "$point" --allow-other --vfs-cache-mode writes --cache-dir "$CACHE" \
      > /work/nas-fuse.log 2>&1 &
    echo $! > /work/nas-fuse.pid
    wait_for 10 mountpoint -q "$point"
  else
    point=/work/nas
    mkdir -p "$point"
    rclone serve nfs "$SRC" --addr "127.0.0.1:$PORT" --vfs-cache-mode full --cache-dir "$CACHE" \
      > /work/nas-nfs.log 2>&1 &
    echo $! > /work/nas-nfs.pid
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
  # One warm pass: read big once, or walk the tree's names (no file is read: each uncached read
  # costs the server milliseconds that every arm's first pass would pay alike).
  case "$kind" in
    big) cat "$point/big" > /dev/null ;;
    tree) find "$point/tree" > /dev/null ;;
  esac
  return 0
}

case "${1:-}" in
  stop) stop ;;
  start) (($# == 3)) || { echo "usage: nas.sh start nfs-cached|nfs-uncached|fuse big|tree|none|wfile|wtree" >&2; exit 2; }
    start "$2" "$3" ;;
  *) echo "usage: nas.sh start SERVER DATA | nas.sh stop" >&2; exit 2 ;;
esac
