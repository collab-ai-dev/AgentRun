#!/usr/bin/env bash
# gVisor's benchmark programs (test/perf/linux) built static without Bazel, for the group gvisor.
#
# Copies test/perf/linux and test/util of a gVisor checkout (the cases name gVisor 9ee2906f5),
# the runfiles stub of the syscall-test shim and the Makefile generator into a work directory,
# then in an ubuntu:26.04 container builds Google Benchmark 1.9.1 from source (Ubuntu ships it
# only as a shared library) and every program with `make -k`, logging to make.log.
# Prints `built <n> benchmark binaries in <work>/bin` (26 expected).
set -euo pipefail
export LC_ALL=C
HERE=$(cd "$(dirname "$0")" && pwd)

usage() {
  echo "usage: scripts/sentry-perf/build-gvisor-bench.sh --gvisor DIR --work-dir DIR [--jobs N]" >&2
  exit 2
}
GVISOR="" WORK="" JOBS=$(nproc)
while (($#)); do
  case "$1" in
    --gvisor) GVISOR=${2:-} ;;
    --work-dir) WORK=${2:-} ;;
    --jobs) JOBS=${2:-} ;;
    *) usage ;;
  esac
  (($# >= 2)) || usage
  shift 2
done
[ -n "$GVISOR" ] && [ -n "$WORK" ] || usage
[ -d "$GVISOR/test/perf/linux" ] && [ -d "$GVISOR/test/util" ] || { echo "not a gVisor checkout: $GVISOR" >&2; exit 1; }
STUB=$HERE/../sentry-syscall-tests/shim/runfiles_stub.cc
[ -f "$STUB" ] || { echo "no runfiles stub at $STUB" >&2; exit 1; }
if [ -e "$WORK" ] && [ -n "$(ls -A "$WORK" 2> /dev/null)" ]; then
  echo "the work directory $WORK is not empty" >&2
  exit 1
fi
mkdir -p "$WORK/test/perf" "$WORK/shim"
WORK=$(cd "$WORK" && pwd)
cp -a "$GVISOR/test/perf/linux" "$WORK/test/perf/"
cp -a "$GVISOR/test/util" "$WORK/test/"
cp "$STUB" "$WORK/shim/runfiles_stub.cc"
cp "$HERE/gvisor_bench_makefile.py" "$WORK/"

docker run --rm --network host -v "$WORK:/gv" -w /gv \
  -e http_proxy="${http_proxy:-}" -e https_proxy="${https_proxy:-}" -e no_proxy="${no_proxy:-}" \
  -e HTTP_PROXY="${HTTP_PROXY:-}" -e HTTPS_PROXY="${HTTPS_PROXY:-}" -e JOBS="$JOBS" \
  ubuntu:26.04 bash -euo pipefail -c "
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q > /dev/null
    apt-get install -y -q ca-certificates g++ make cmake curl python3 libabsl-dev libgtest-dev libgmock-dev \
      libcap-dev linux-libc-dev > /dev/null
    curl -fsSL -o /tmp/benchmark.tar.gz https://github.com/google/benchmark/archive/refs/tags/v1.9.1.tar.gz
    echo '32131c08ee31eeff2c8968d7e874f3cb648034377dfc32a4c377fa8796d84981  /tmp/benchmark.tar.gz' | sha256sum -c -
    mkdir -p /tmp/benchmark && tar -C /tmp/benchmark --strip-components=1 -xzf /tmp/benchmark.tar.gz
    cmake -S /tmp/benchmark -B /tmp/benchmark/build -DCMAKE_BUILD_TYPE=Release -DBENCHMARK_ENABLE_TESTING=OFF \
      -DBENCHMARK_ENABLE_GTEST_TESTS=OFF -DBENCHMARK_ENABLE_WERROR=OFF -DCMAKE_INSTALL_PREFIX=/opt/benchmark > /dev/null
    cmake --build /tmp/benchmark/build -j \$JOBS > /dev/null
    cmake --install /tmp/benchmark/build > /dev/null
    python3 gvisor_bench_makefile.py
    make -k -j \$JOBS -f Makefile.gen all > make.log 2>&1 || true
    chown -R $(id -u):$(id -g) /gv
  "
n=$(ls "$WORK"/bin/*_benchmark 2> /dev/null | wc -l)
echo "built $n benchmark binaries in $WORK/bin"
((n > 0)) || { echo "no program was built; see $WORK/make.log" >&2; exit 1; }
