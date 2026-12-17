#!/usr/bin/env bash
# Build gVisor's Linux syscall tests without Bazel, as static binaries on an ext4 image (gv.ext4).
#
# The work directory gets copies of test/syscalls/linux and test/util of a gVisor checkout (at the
# pinned commit f146ea385), the shims and the Makefile generator. One list of flags in the mount
# test mixes an int and an unsigned int, which g++ refuses to deduce: the copy casts it. The build
# runs in ubuntu:26.04 (an older absl is too old for the tests); `make -k` leaves out a binary that
# fails to build, so the count printed must be 262 (the one source that does not build is an
# arm64 test of pointer authentication).
set -euo pipefail
export LC_ALL=C

usage() {
  cat >&2 <<'EOF'
usage: build.sh --gvisor DIR --work-dir DIR [--jobs N]

  --gvisor DIR     a gVisor checkout (test/syscalls/linux and test/util)
  --work-dir DIR   where the copy, the objects, bin/, make.log and gv.ext4 go
  --jobs N         make's jobs (default nproc)

The proxy variables http_proxy, https_proxy and no_proxy pass into the build container when set.
EOF
  exit 2
}

GVISOR="" WORK="" JOBS=$(nproc)
while (($#)); do
  case $1 in
    --gvisor) GVISOR=${2:-}; shift 2 || usage ;;
    --work-dir) WORK=${2:-}; shift 2 || usage ;;
    --jobs) JOBS=${2:-}; shift 2 || usage ;;
    -h | --help) usage ;;
    *) echo "build.sh: unknown argument $1" >&2; usage ;;
  esac
done
[[ -n $GVISOR && -n $WORK ]] || usage
[[ $JOBS =~ ^[1-9][0-9]*$ ]] || { echo "build.sh: --jobs is a positive integer" >&2; usage; }
[[ -d $GVISOR/test/syscalls/linux && -d $GVISOR/test/util ]] ||
  { echo "build.sh: $GVISOR holds no test/syscalls/linux and test/util" >&2; exit 2; }
command -v docker > /dev/null || { echo "build.sh: docker is required" >&2; exit 1; }
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$WORK"
WORK=$(realpath -e "$WORK")

rm -rf "$WORK/test" "$WORK/shim"
mkdir -p "$WORK/test/syscalls"
cp -a "$GVISOR/test/syscalls/linux" "$WORK/test/syscalls/linux"
cp -a "$GVISOR/test/util" "$WORK/test/util"
cp -a "$HERE/shim" "$WORK/shim"
cp "$HERE/generate_makefile.py" "$WORK/generate_makefile.py"

# g++ cannot deduce an initializer list of int and unsigned int.
sed -i 's/{static_cast<int>(MS_BIND), MS_BIND | MS_REC}/{static_cast<int>(MS_BIND), static_cast<int>(MS_BIND | MS_REC)}/' \
  "$WORK/test/syscalls/linux/mount.cc"

proxy=()
for v in http_proxy https_proxy no_proxy; do
  [[ -z ${!v:-} ]] || proxy+=(-e "$v=${!v}")
done
docker run --rm --network host "${proxy[@]}" -v "$WORK:/gv" -w /gv ubuntu:26.04 bash -c "
  set -e
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq
  apt-get install -y -qq --no-install-recommends g++ make python3 libabsl-dev libgtest-dev libgmock-dev libcap-dev \
    linux-libc-dev libfuse3-dev > /dev/null
  python3 generate_makefile.py
  make -k -j $JOBS -f Makefile.gen all > make.log 2>&1 || true
  chown -R $(id -u):$(id -g) /gv
"

count=$(find "$WORK/bin" -maxdepth 1 -name '*_test' -type f | wc -l)
rm -rf "$WORK/img" "$WORK/gv.ext4"
mkdir -p "$WORK/img"
cp -a "$WORK/bin" "$WORK/img/bin"
truncate -s 4G "$WORK/gv.ext4"
mkfs.ext4 -q -F -L gv -d "$WORK/img" "$WORK/gv.ext4"
rm -rf "$WORK/img"
echo "built $count test binaries; image: $WORK/gv.ext4"
