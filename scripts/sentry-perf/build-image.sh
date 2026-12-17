#!/usr/bin/env bash
# The benchmark root image that every arm of the performance comparison shares: Ubuntu 24.04 with
# the benchmark tools, the fixtures under /opt/bench and gVisor's runsc, as one ext4 file.
#
# The image's manifest (/opt/bench/MANIFEST, copied to <out>.manifest) is its identity in the
# baseline key: runsc's version, every package's version, the fixtures' digests, the base image's
# digest, the gVisor release and the docker image id.
#
# Pitfalls kept from earlier builds: lat_proc exec needs /var/tmp/lmbench/hello (without it the row
# measures a fork and a failed exec); Ubuntu's /usr/bin/perf is a wrapper that refuses a kernel
# without its package, so the real binary is linked; ubuntu:24.04 already has user 1000; Node 18
# tries only the first address of a name, so an IPv6-only proxy hangs npm until address-family
# autoselection is on (a docker layer cache hides such a hang).
set -euo pipefail
export LC_ALL=C

usage() {
  cat >&2 <<'EOF'
usage: scripts/sentry-perf/build-image.sh --out FILE --work-dir DIR [--size 16G]
                                          [--gvisor-release 20261109] [--gvisor-sha512 HEX] [--gvisor-url URL]
  The SHA-512 defaults to that of the pinned release; another release needs its own.
  http_proxy and https_proxy, when set, are passed to the build.
EOF
  exit 2
}
PINNED_RELEASE=20261109
PINNED_SHA512=1a6b8f74c37b4931ef473f67ec1f601690855bedc52ac709f2fac965c69677aa0426ef44598d8eee1aed72cfdb9df87a2a5f352cb3348880fc61a7732bc10f2a
OUT="" WORK="" SIZE=16G RELEASE=$PINNED_RELEASE GVISOR_SHA512="" GVISOR_URL=""
while (($#)); do
  case "$1" in
    --out) OUT=${2:-} ;;
    --work-dir) WORK=${2:-} ;;
    --size) SIZE=${2:-} ;;
    --gvisor-release) RELEASE=${2:-} ;;
    --gvisor-sha512) GVISOR_SHA512=${2:-} ;;
    --gvisor-url) GVISOR_URL=${2:-} ;;
    *) usage ;;
  esac
  (($# >= 2)) || usage
  shift 2
done
[ -n "$OUT" ] && [ -n "$WORK" ] || usage
if [ -z "$GVISOR_SHA512" ]; then
  [ "$RELEASE" = "$PINNED_RELEASE" ] || { echo "release $RELEASE needs --gvisor-sha512" >&2; exit 2; }
  GVISOR_SHA512=$PINNED_SHA512
fi
for tool in docker curl sha512sum mkfs.ext4 tar; do
  command -v "$tool" > /dev/null || { echo "the host lacks $tool" >&2; exit 1; }
done
[ -e "$OUT" ] && { echo "$OUT exists" >&2; exit 1; }
if [ -e "$WORK" ] && [ -n "$(ls -A "$WORK" 2> /dev/null)" ]; then
  echo "the work directory $WORK is not empty" >&2
  exit 1
fi
mkdir -p "$WORK/context/fixtures/bin" "$WORK/context/fixtures/npm-app" "$WORK/context/gvisor"
WORK=$(cd "$WORK" && pwd)
C=$WORK/context
GVISOR_URL=${GVISOR_URL:-https://storage.googleapis.com/gvisor/releases/release/$RELEASE/x86_64/gvisor.tar.bz2}

echo "build-image: gVisor $RELEASE"
curl -fsSL --retry 3 -o "$WORK/gvisor.tar.bz2" "$GVISOR_URL"
echo "$GVISOR_SHA512  $WORK/gvisor.tar.bz2" | sha512sum -c - > /dev/null || {
  echo "gVisor's archive does not match its SHA-512" >&2
  exit 1
}
# runsc finds its sidecars in gvisor-bin/ beside it.
tar -C "$C/gvisor" -xjf "$WORK/gvisor.tar.bz2"
[ -n "$(find "$C/gvisor" -name runsc -type f | head -1)" ] || { echo "no runsc in the archive" >&2; exit 1; }

cat > "$C/fixtures/nginx.conf" <<'EOF'
worker_processes 4;
daemon off;
pid nginx.pid;
error_log stderr warn;
events { worker_connections 4096; }
http {
  access_log off;
  sendfile on;
  tcp_nopush on;
  keepalive_requests 1000000;
  keepalive_timeout 65;
  client_body_temp_path temp-body;
  proxy_temp_path temp-proxy;
  fastcgi_temp_path temp-fastcgi;
  uwsgi_temp_path temp-uwsgi;
  scgi_temp_path temp-scgi;
  server {
    listen 127.0.0.1:8090 reuseport;
    root /opt/bench/www;
  }
}
EOF

cat > "$C/fixtures/bin/fio-file" <<'EOF'
#!/bin/bash
# Writes the 1 GiB file of the fio cases once; a later setup finds it whole and keeps it.
set -e
f=${1:?usage: fio-file PATH}
mkdir -p "$(dirname "$f")"
if [ "$(stat -c %s "$f" 2> /dev/null || echo 0)" != 1073741824 ]; then
  fio --name=fill --filename="$f" --size=1g --rw=write --bs=1m --ioengine=psync --end_fsync=1 \
    --output=/dev/null
fi
EOF
chmod 755 "$C/fixtures/bin/fio-file"

cat > "$C/fixtures/bin/sqlite-load.py" <<'EOF'
#!/usr/bin/env python3
"""20,000 rows in 200 transactions into a fresh SQLite database (rollback journal)."""
import os
import sqlite3
import sys

path = sys.argv[1]
for suffix in ("", "-journal", "-wal", "-shm"):
    try:
        os.unlink(path + suffix)
    except FileNotFoundError:
        pass
db = sqlite3.connect(path)
db.execute("create table t (id integer primary key, name text, value real)")
db.commit()
for txn in range(200):
    with db:
        db.executemany("insert into t (name, value) values (?, ?)",
                       (("row-%d-%d" % (txn, i), txn * 100 + i) for i in range(100)))
count = db.execute("select count(*) from t").fetchone()[0]
db.close()
if count != 20000:
    sys.exit("sqlite-load: %d rows" % count)
EOF
chmod 755 "$C/fixtures/bin/sqlite-load.py"

cat > "$C/fixtures/npm-app/package.json" <<'EOF'
{
  "name": "sentry-perf-npm-app",
  "version": "1.0.0",
  "private": true,
  "dependencies": {
    "axios": "1.7.9",
    "eslint": "8.57.1",
    "express": "4.21.2",
    "jest": "29.7.0",
    "lodash": "4.17.21",
    "typescript": "5.7.2"
  }
}
EOF

cat > "$C/Dockerfile" <<'EOF'
FROM ubuntu:24.04
ARG http_proxy
ARG https_proxy
ENV DEBIAN_FRONTEND=noninteractive
RUN sed -i 's/^Types: deb$/Types: deb deb-src/' /etc/apt/sources.list.d/ubuntu.sources \
 && apt-get update \
 && apt-get install -y --no-install-recommends \
      lmbench sysbench fio iperf3 netperf redis-server redis-tools nginx-light wrk apache2-utils \
      ripgrep sqlite3 linux-tools-generic python3 python3-pip python3-venv nodejs npm git gcc g++ make \
      ca-certificates curl iproute2 util-linux procps findutils coreutils tar gzip xz-utils dpkg-dev \
      nfs-common fuse3 e2fsprogs kmod \
 && rm -rf /var/lib/apt/lists/*
# lmbench's programs on the bench's PATH, and the program lat_proc exec runs.
RUN mkdir -p /opt/bench /var/tmp/lmbench \
 && ln -s "$(dirname "$(dpkg -L lmbench | grep '/lat_syscall$' | head -1)")" /opt/bench/lmbin \
 && cp "$(dpkg -L lmbench | grep '/hello$' | head -1)" /var/tmp/lmbench/hello
# The real perf binary, not Ubuntu's wrapper that wants a package of the running kernel.
RUN ln -sf "$(ls -d /usr/lib/linux-tools/*/perf | sort -V | tail -1)" /usr/local/bin/perf
# The redis source (tar and make cases) and a bare repository of it (git cases).
RUN cd /tmp && apt-get update && apt-get source --download-only redis \
 && cp /tmp/redis_*.orig.tar.gz /opt/bench/redis.orig.tar.gz \
 && mkdir /tmp/redis && tar -C /tmp/redis --strip-components=1 -xzf /opt/bench/redis.orig.tar.gz \
 && git -C /tmp/redis init -q && git -C /tmp/redis add -A \
 && git -C /tmp/redis -c user.name=bench -c user.email=bench@localhost commit -q -m redis \
 && git clone -q --bare /tmp/redis /opt/bench/redis.git \
 && rm -rf /tmp/redis* /var/lib/apt/lists/*
COPY fixtures/ /opt/bench/
COPY gvisor/ /opt/gvisor/
RUN mkdir -p /opt/bench/www && head -c 4096 /dev/urandom > /opt/bench/www/4k.bin \
 && runsc=$(find /opt/gvisor -name runsc -type f | head -1) && [ "$runsc" = /opt/gvisor/runsc ] \
    || ln -sf "$runsc" /opt/gvisor/runsc
RUN cd /opt/bench/npm-app && NODE_OPTIONS=--enable-network-family-autoselection \
    npm install --cache /opt/bench/npm-cache --no-audit --no-fund --loglevel=error \
 && rm -rf node_modules
RUN pip3 download --break-system-packages -q -d /opt/bench/wheels requests flask numpy \
 || pip3 download -q -d /opt/bench/wheels requests flask numpy
RUN { echo "runsc $(/opt/gvisor/runsc --version 2> /dev/null | head -1)"; \
      dpkg-query -W -f 'deb ${Package} ${Version}\n'; \
      echo "node $(node --version) npm $(npm --version)"; \
      cd /opt/bench && find bin nginx.conf npm-app/package.json npm-app/package-lock.json www redis.orig.tar.gz \
        -type f -exec sha256sum {} + | sed 's/^/fixture /'; \
      ls /opt/bench/wheels | sed 's/^/wheel /'; \
    } > /opt/bench/MANIFEST
EOF

echo "build-image: docker build (log in $WORK/build.log)"
tag=sentry-perf-image:$$
if ! docker build --network host --build-arg http_proxy="${http_proxy:-}" --build-arg https_proxy="${https_proxy:-}" \
  -t "$tag" "$C" > "$WORK/build.log" 2>&1; then
  tail -30 "$WORK/build.log" >&2
  exit 1
fi
image_id=$(docker image inspect -f '{{.Id}}' "$tag")
base_digest=$(docker image inspect -f '{{index .RepoDigests 0}}' ubuntu:24.04 2> /dev/null || echo unknown)
container=$(docker create "$tag")
mkdir -p "$WORK/root"
docker export "$container" | tar -C "$WORK/root" -xf -
docker rm "$container" > /dev/null
docker rmi "$tag" > /dev/null
printf '127.0.0.1 localhost\n::1 localhost ip6-localhost ip6-loopback\n' > "$WORK/root/etc/hosts"
{
  echo "base $base_digest"
  echo "gvisor_release $RELEASE sha512 $GVISOR_SHA512"
  echo "docker_image $image_id"
} >> "$WORK/root/opt/bench/MANIFEST"
truncate -s "$SIZE" "$OUT"
mkfs.ext4 -q -F -L sentryperf -d "$WORK/root" "$OUT"
cp "$WORK/root/opt/bench/MANIFEST" "$OUT.manifest"
echo "built $OUT"
cat "$OUT.manifest"
