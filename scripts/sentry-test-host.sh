#!/usr/bin/env bash
# The host and inputs check of the sentry's regression, and its smoke boot: fail in seconds what
# would otherwise fail at the end of an hour's run.
#
# Groups, in this order: the host (Linux x86_64 with /dev/kvm, CPUs, memory, free space), the tools
# of a run (QEMU with microvm pcie=, the disk and archive tools, Python 3 that compiles the gates,
# and the gate's own tests, which must pass here), the tools of a build (--build), and each input
# named. --smoke runs every group and then boots the kernel once with the sentry: a sentry of
# another switcher revision than the kernel's fails here.
#
# One line a check: `ok`, `warn` or `FAIL`, under `== <group>` headers. Exit 1 when a check failed,
# 0 otherwise, 2 on bad usage.
set -uo pipefail
export LC_ALL=C

KERNEL_FAULT='(^|\[ *[0-9]+\.[0-9]+\](\[ *[CT][0-9]+\])? )(Kernel panic|Oops:|BUG:|WARNING: CPU:|general protection fault|KASAN:|Call Trace:)'

usage() {
  cat >&2 <<'EOF'
usage: sentry-test-host.sh [--build] [--kernel BZIMAGE] [--sentry B] [--fuzzer B] [--busybox B]
                           [--census-image F] [--gvisor-dir D | --gvisor-image F] [--gvisor-rootfs F]
                           [--runtime-image F]... [--work-dir D] [--smoke]

  --build            also check the tools of a build (cargo, a musl C compiler, Docker, the kernel's)
  --kernel F         the guest kernel: a bzImage whose configuration has CONFIG_ASPACE_SWITCHER=y
  --sentry, --fuzzer, --busybox B
                     static x86-64 ELF files (no interpreter)
  --census-image F   the census image (bash and python3 in it)
  --gvisor-dir D     a directory with gv.ext4 and native-baseline.tsv
  --gvisor-image F   gVisor's test image
  --gvisor-rootfs F  the root image of gVisor's guest (bash, python3, ip)
  --runtime-image F  a runtime image; repeat for each
  --work-dir D       where the runs go (default the current directory)
  --smoke            after every group, boot the kernel once with the sentry; needs --kernel, --sentry
                     and --busybox
EOF
  exit 2
}

BUILD=no KERNEL="" SENTRY="" FUZZER="" BUSYBOX="" CENSUS="" GVDIR="" GVIMAGE="" GVROOT="" WORK=$PWD SMOKE=no
RUNTIME_IMAGES=()
while (($#)); do
  case $1 in
    --build) BUILD=yes; shift ;;
    --kernel) KERNEL=${2:-}; shift 2 || usage ;;
    --sentry) SENTRY=${2:-}; shift 2 || usage ;;
    --fuzzer) FUZZER=${2:-}; shift 2 || usage ;;
    --busybox) BUSYBOX=${2:-}; shift 2 || usage ;;
    --census-image) CENSUS=${2:-}; shift 2 || usage ;;
    --gvisor-dir) GVDIR=${2:-}; shift 2 || usage ;;
    --gvisor-image) GVIMAGE=${2:-}; shift 2 || usage ;;
    --gvisor-rootfs) GVROOT=${2:-}; shift 2 || usage ;;
    --runtime-image) RUNTIME_IMAGES+=("${2:-}"); shift 2 || usage ;;
    --work-dir) WORK=${2:-}; shift 2 || usage ;;
    --smoke) SMOKE=yes; shift ;;
    -h | --help) usage ;;
    *) echo "sentry-test-host.sh: unknown argument $1" >&2; usage ;;
  esac
done
[[ $SMOKE == no || (-n $KERNEL && -n $SENTRY && -n $BUSYBOX) ]] ||
  { echo "sentry-test-host.sh: --smoke needs --kernel, --sentry and --busybox" >&2; usage; }
[[ -z $GVDIR || -z $GVIMAGE ]] || { echo "sentry-test-host.sh: --gvisor-dir or --gvisor-image, not both" >&2; usage; }
REPO=$(cd "$(dirname "$0")/.." && pwd)

FAILED=0
ok() { printf '%-6s%s\n' ok "$*"; }
warn() { printf '%-6s%s\n' warn "$*"; }
fail() { printf '%-6s%s\n' FAIL "$*"; FAILED=1; }
group() { printf '== %s\n' "$*"; }
have() { command -v "$1" > /dev/null 2>&1; }
need() { if have "$1"; then ok "$1"; else fail "$1 is not on PATH"; fi; }

static_elf() {
  python3 - "$1" << 'PY'
import struct, sys
with open(sys.argv[1], "rb") as f:
    head = f.read(64)
    if head[:4] != b"\x7fELF" or head[4] != 2 or struct.unpack_from("<H", head, 18)[0] != 62:
        sys.exit("not an x86-64 ELF file")
    phoff, = struct.unpack_from("<Q", head, 32)
    phentsize, phnum = struct.unpack_from("<HH", head, 54)
    for i in range(phnum):
        f.seek(phoff + i * phentsize)
        if struct.unpack("<I", f.read(4))[0] == 3:
            sys.exit("dynamically linked: the guest has no loader for it")
PY
}

# image_has IMAGE PATH: debugfs finds PATH in the ext4 image.
image_has() { debugfs -R "stat $2" "$1" 2>&1 | grep -q '^Inode:'; }

check_host() {
  group "the host"
  local os arch
  os=$(uname -s) arch=$(uname -m)
  if [[ $os == Linux && $arch == x86_64 ]]; then ok "Linux x86_64"; else fail "$os $arch: the guests need Linux x86_64"; fi
  if [[ -r /dev/kvm && -w /dev/kvm ]]; then ok "/dev/kvm"; else fail "/dev/kvm is not readable and writable"; fi
  CPUS=$(nproc)
  if ((CPUS >= 32)); then ok "$CPUS CPUs"; else warn "$CPUS CPUs: fewer than 32, so the guests run fewer at once"; fi
  local kib
  kib=$(awk '$1 == "MemAvailable:" { print $2 }' /proc/meminfo 2> /dev/null)
  MEM_GIB=$((${kib:-0} / 1048576))
  if ((MEM_GIB < 32)); then
    fail "$MEM_GIB GiB available: a gVisor or runtime guest takes 32 GiB"
  elif ((MEM_GIB < 168)); then
    warn "$MEM_GIB GiB available: under 168 GiB (8 + 5 x 32 GiB), the side-by-side guests run fewer at once"
  else
    ok "$MEM_GIB GiB available"
  fi
  local free
  free=$(df -P --block-size=1G "$WORK" 2> /dev/null | awk 'NR == 2 { print $4 }')
  if [[ -z $free ]]; then
    fail "cannot read the free space of $WORK"
  elif ((free < 60)); then
    warn "$free GiB free in $WORK: under 60 GiB"
  else
    ok "$free GiB free in $WORK"
  fi
}

check_tools() {
  group "the tools of a run"
  if have qemu-system-x86_64; then
    if qemu-system-x86_64 -machine microvm,help 2>&1 | grep -q 'pcie='; then
      ok "qemu-system-x86_64 with microvm pcie="
    else
      fail "qemu-system-x86_64 lists no microvm pcie=: QEMU 6.0 or later is needed"
    fi
  else
    fail "qemu-system-x86_64 is not on PATH"
  fi
  local t
  for t in qemu-img debugfs mkfs.ext4 cpio gzip truncate timeout md5sum sha256sum realpath flock python3; do need "$t"; done
  have python3 || return
  local cache f
  cache=$(mktemp -d)
  for f in sentry-regression-gate.py sentry-census/compare.py sentry-syscall-tests/compare.py sentry-runtime-tests/gate.py; do
    if [[ ! -f $REPO/scripts/$f ]]; then
      fail "scripts/$f is missing"
    elif PYTHONPYCACHEPREFIX=$cache python3 -m py_compile "$REPO/scripts/$f" 2> /dev/null; then
      ok "python3 compiles scripts/$f"
    else
      fail "python3 does not compile scripts/$f"
    fi
  done
  rm -rf "$cache"
  local out
  if out=$(PYTHONDONTWRITEBYTECODE=1 python3 "$REPO/scripts/sentry-regression-gate.test.py" 2>&1); then
    ok "the gate passes its own tests"
  else
    fail "the gate fails its own tests:"
    printf '%s\n' "$out" | tail -n 20 | sed 's/^/      /'
  fi
}

check_build() {
  group "the tools of a build"
  if have cargo; then
    ok "cargo"
  elif [[ -x $HOME/.cargo/bin/cargo ]]; then
    ok "cargo in ~/.cargo/bin (the driver puts it on PATH)"
  else
    fail "cargo is not on PATH nor in ~/.cargo/bin"
  fi
  if have x86_64-linux-musl-gcc || have musl-gcc; then ok "a C compiler for musl"; else fail "no x86_64-linux-musl-gcc or musl-gcc"; fi
  if ! have docker; then
    fail "docker is not on PATH"
  elif docker info > /dev/null 2>&1; then
    ok "docker and its daemon"
  else
    fail "docker's daemon does not answer"
  fi
  local t
  for t in git curl make gcc flex bison bc objcopy; do need "$t"; done
  for t in /usr/include/openssl/ssl.h /usr/include/libelf.h; do
    if [[ -f $t ]]; then ok "$t"; else fail "$t is missing: the kernel's build needs it"; fi
  done
}

check_inputs() {
  group "the inputs"
  if [[ -n $KERNEL ]]; then
    if [[ ! -f $KERNEL ]]; then
      fail "no kernel $KERNEL"
    elif [[ $(dd if="$KERNEL" bs=1 skip=514 count=4 2> /dev/null) != HdrS ]]; then
      fail "$KERNEL is not a bzImage"
    else
      local config=""
      if [[ -f $KERNEL.config ]]; then config=$KERNEL.config; elif [[ -f $(dirname "$KERNEL")/config ]]; then config=$(dirname "$KERNEL")/config; fi
      if [[ -z $config ]]; then
        warn "$KERNEL: no configuration beside it, the switcher is not checked"
      elif grep -q '^CONFIG_ASPACE_SWITCHER=y' "$config"; then
        ok "$KERNEL has the switcher ($config)"
      else
        fail "$KERNEL: $config has no CONFIG_ASPACE_SWITCHER=y"
      fi
    fi
  fi
  local name file why
  for name in sentry fuzzer busybox; do
    case $name in sentry) file=$SENTRY ;; fuzzer) file=$FUZZER ;; busybox) file=$BUSYBOX ;; esac
    [[ -n $file ]] || continue
    if [[ ! -f $file ]]; then
      fail "no $name $file"
    elif why=$(static_elf "$file" 2>&1); then
      ok "$name $file is a static x86-64 ELF file"
    else
      fail "$name $file: $why"
    fi
  done
  if [[ -n $CENSUS ]]; then
    if [[ ! -f $CENSUS ]]; then
      fail "no census image $CENSUS"
    else
      for file in /usr/bin/bash /usr/bin/python3; do
        if image_has "$CENSUS" "$file"; then ok "the census image holds $file"; else fail "the census image holds no $file"; fi
      done
      # The census image's build writes census.manifest beside census.ext4, whatever the image is called later.
      [[ -f $(dirname "$CENSUS")/census.manifest ]] || warn "no census.manifest beside the census image $CENSUS"
    fi
  fi
  if [[ -n $GVDIR ]]; then
    for file in gv.ext4 native-baseline.tsv; do
      if [[ -f $GVDIR/$file ]]; then ok "$GVDIR/$file"; else fail "no $GVDIR/$file"; fi
    done
  fi
  if [[ -n $GVIMAGE ]]; then
    if [[ -f $GVIMAGE ]]; then ok "gVisor's test image $GVIMAGE"; else fail "no gVisor test image $GVIMAGE"; fi
  fi
  if [[ -n $GVROOT ]]; then
    if [[ ! -f $GVROOT ]]; then
      fail "no gVisor root image $GVROOT"
    else
      for file in /usr/bin/bash /usr/bin/python3; do
        if image_has "$GVROOT" "$file"; then ok "gVisor's root image holds $file"; else fail "gVisor's root image holds no $file"; fi
      done
      if image_has "$GVROOT" /usr/bin/ip || image_has "$GVROOT" /usr/sbin/ip || image_has "$GVROOT" /sbin/ip; then
        ok "gVisor's root image holds ip"
      else
        fail "gVisor's root image holds no ip"
      fi
    fi
  fi
  for file in "${RUNTIME_IMAGES[@]}"; do
    if [[ ! -f $file ]]; then
      fail "no runtime image $file"
    else
      ok "runtime image $file"
      [[ -f ${file%.ext4}.manifest ]] || warn "no ${file%.ext4}.manifest beside $file"
    fi
  done
}

# The smoke boot: busybox, the sentry and the bind helper in an initramfs; /init copies them into a
# tmpfs and switches to it, since the sentry's confinement moves its root, which the initial
# rootfs refuses. stage2 runs one command in the sentry and powers off.
smoke() {
  group "the smoke boot"
  local t
  for t in qemu-system-x86_64 cpio gzip timeout; do have "$t" || { fail "$t is not on PATH"; return; }; done
  local dir
  dir=$(mktemp -d "${TMPDIR:-/tmp}/sentry-smoke.XXXXXX")
  mkdir -p "$dir/init/bin" "$dir/init/dev" "$dir/init/proc" "$dir/init/sys" "$dir/init/mnt"
  cp "$BUSYBOX" "$dir/init/bin/busybox"
  cp "$SENTRY" "$dir/init/agentrun-sentry"
  cp "$REPO/scripts/sentry-binds.sh" "$dir/init/sentry-binds.sh"
  cat > "$dir/init/init" << 'EOF'
#!/bin/busybox sh
/bin/busybox --install -s /bin
mount -t tmpfs tmpfs /mnt
for f in bin agentrun-sentry sentry-binds.sh stage2; do cp -a "/$f" /mnt/; done
mkdir -p /mnt/dev /mnt/proc /mnt/sys /mnt/run /mnt/tmp
exec switch_root /mnt /stage2
EOF
  cat > "$dir/init/stage2" << 'EOF'
#!/bin/sh
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
mount -t tmpfs tmpfs /run
mount -t tmpfs -o mode=1777 tmpfs /tmp
mkdir -p /run/sentry-root
if [ -e /dev/aspace ]; then echo "smoke: /dev/aspace"; else echo "smoke: no /dev/aspace"; fi
. /sentry-binds.sh
# shellcheck disable=SC2046
/agentrun-sentry --confine /run/sentry-root $(sentry_binds /agentrun-sentry / /tmp) --uid 0 --gid 0 --cwd /tmp \
  --exec /bin/busybox sh -c 'echo "smoke: ran in the sentry as $(id -u)"' < /dev/null 2>&1
echo "smoke: the sentry's status $?"
poweroff -f
EOF
  chmod 755 "$dir/init/init" "$dir/init/stage2"
  (cd "$dir/init" && find . | cpio -o -H newc --quiet | gzip -1) > "$dir/init.cpio.gz"
  timeout 120 qemu-system-x86_64 -M microvm,rtc=off -enable-kvm -cpu host -smp 2 -m 1024 \
    -nodefaults -no-user-config -nographic -no-reboot -serial stdio \
    -kernel "$KERNEL" -initrd "$dir/init.cpio.gz" \
    -append "console=ttyS0 rdinit=/init aspace=on ia32_emulation=off panic=1 oops=panic loglevel=5" \
    < /dev/null > "$dir/console.log" 2>&1
  local rc=$?
  if grep -aqE "$KERNEL_FAULT" "$dir/console.log"; then
    fail "the smoke boot's kernel reported a fault (console kept in $dir):"
    grep -aE -m 5 "$KERNEL_FAULT" "$dir/console.log" | sed 's/^/      /'
  elif grep -aq 'smoke: ran in the sentry as 0' "$dir/console.log" &&
    grep -aq "smoke: the sentry's status 0" "$dir/console.log"; then
    # The markers may share a console line with the kernel's output: they are found anywhere in a line.
    ok "$SENTRY runs on $KERNEL: $(grep -a 'smoke: .*aspace' "$dir/console.log" | head -n 1 | sed 's/.*smoke: //')"
    rm -rf "$dir"
  else
    fail "$SENTRY did not run in the sentry on $KERNEL (QEMU $rc; console kept in $dir):"
    grep -aE 'smoke:|agentrun-sentry|revision|aspace' "$dir/console.log" | tail -n 8 | sed 's/^/      /'
  fi
}

check_host
check_tools
[[ $BUILD == no ]] || check_build
check_inputs
[[ $SMOKE == no ]] || smoke
exit "$FAILED"
