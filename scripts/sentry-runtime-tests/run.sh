#!/usr/bin/env bash
# Boot one QEMU guest of one runtime's image and run its test suite in one mode: natively, or each
# unit in a sentry of its own.
#
# The guest's network is that of a container on Docker's default bridge: IPv4 out through QEMU's
# user network and resolver, no IPv6, /etc/hosts names for the loopback addresses, the host's
# /etc/services where the image has none, a default route (a multicast join answers ENODEV without
# one) and no duplicate address detection on eth0. services.sh starts natively the servers a suite
# reaches (PHP's databases) before the runner, which prints RUNNER_EXIT <n> as it ends.
#
# The report directory holds run.log, exit-status (written as this script ends, 129/130/143 on
# HUP/INT/TERM), digests (the kernel and the sentry the guest ran), init/ (with the filter file
# `tests`, empty for a whole run), init.cpio.gz, root.qcow2, res.ext4 and res/ (<mode>.tsv,
# <mode>.reasons.tsv, out-<mode>/).
#
# Exit status: 0 the suite ran; 2 usage; 3 the guest never booted (6 attempts); 4 the guest did not
# finish its suite; 5 the suite's runner failed; 6 the guest's kernel reported a fault. The guest's
# markers (guest-ready, GUEST_DONE) count anywhere in a console line: kernel output may share it.
set -euo pipefail
export LC_ALL=C

KERNEL_FAULT='(^|\[ *[0-9]+\.[0-9]+\](\[ *[CT][0-9]+\])? )(Kernel panic|Oops:|BUG:|WARNING: CPU:|general protection fault|KASAN:|Call Trace:)'

usage() {
  cat >&2 <<'EOF'
usage: run.sh --image RT_EXT4 --kernel BZIMAGE --sentry BINARY --busybox BINARY --report-dir DIR [options]

  --image FILE         the runtime's image (<runtime>.ext4 from build-image.sh)
  --kernel FILE        the guest kernel (bzImage) with the switcher
  --sentry FILE        the static sentry
  --busybox FILE       a static busybox for the initramfs
  --report-dir DIR     where the run leaves its files
  --modes MODE         native or sentry (default sentry)
  --jobs N             vCPUs and workers (default 16)
  --unit-seconds N     a unit's limit; 0 takes the runtime's own (default 0)
  --tests REGEX        only the units, or the units of the tests, that match (a gate's run takes none)
  --memory-mib N       the guest's memory (default 32768)
  --no-rerun           no second pass over the failed units
  --lock-order         the sentry writes its lock-order record to /res/lock-order.log
EOF
  exit 2
}

IMAGE="" KERNEL="" SENTRY="" BUSYBOX="" REPORT="" MODES=sentry JOBS=16 UNIT_SECONDS=0 TESTS="" MEMORY=32768
RERUN=1 LOCK_ORDER=no
while (($#)); do
  case $1 in
    --image) IMAGE=${2:-}; shift 2 || usage ;;
    --kernel) KERNEL=${2:-}; shift 2 || usage ;;
    --sentry) SENTRY=${2:-}; shift 2 || usage ;;
    --busybox) BUSYBOX=${2:-}; shift 2 || usage ;;
    --report-dir) REPORT=${2:-}; shift 2 || usage ;;
    --modes) MODES=${2:-}; shift 2 || usage ;;
    --jobs) JOBS=${2:-}; shift 2 || usage ;;
    --unit-seconds) UNIT_SECONDS=${2:-}; shift 2 || usage ;;
    --tests) TESTS=${2:-}; shift 2 || usage ;;
    --memory-mib) MEMORY=${2:-}; shift 2 || usage ;;
    --no-rerun) RERUN=0; shift ;;
    --lock-order) LOCK_ORDER=yes; shift ;;
    -h | --help) usage ;;
    *) echo "run.sh: unknown argument $1" >&2; usage ;;
  esac
done
[[ -n $IMAGE && -n $KERNEL && -n $SENTRY && -n $BUSYBOX && -n $REPORT ]] ||
  { echo "run.sh: --image, --kernel, --sentry, --busybox and --report-dir are required" >&2; usage; }
[[ $MODES == native || $MODES == sentry ]] || { echo "run.sh: --modes is native or sentry" >&2; usage; }
[[ $JOBS =~ ^[1-9][0-9]*$ && $MEMORY =~ ^[1-9][0-9]*$ && $UNIT_SECONDS =~ ^[0-9]+$ ]] ||
  { echo "run.sh: --jobs and --memory-mib are positive integers, --unit-seconds an integer" >&2; usage; }
for f in "$IMAGE" "$KERNEL" "$SENTRY" "$BUSYBOX"; do
  [[ -f $f ]] || { echo "run.sh: no file $f" >&2; exit 2; }
done
IMAGE=$(realpath -e "$IMAGE") KERNEL=$(realpath -e "$KERNEL")
mkdir -p "$REPORT"
REPORT=$(realpath -e "$REPORT")
HERE=$(cd "$(dirname "$0")" && pwd)

rm -f "$REPORT/exit-status"
trap 'echo "$?" > "$REPORT/exit-status"' EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

kernel_fault() {
  grep -aqE "$KERNEL_FAULT" "$REPORT/run.log" || return 0
  echo "the guest's kernel reported a fault:" >&2
  grep -aE -m 5 "$KERNEL_FAULT" "$REPORT/run.log" >&2
  exit 6
}

INIT=$REPORT/init
rm -rf "$INIT" "$REPORT/res"
mkdir -p "$INIT/bin" "$INIT/files" "$INIT/dev" "$INIT/proc" "$INIT/sys" "$INIT/mnt"
cp "$BUSYBOX" "$INIT/bin/busybox"
cp "$SENTRY" "$INIT/files/agentrun-sentry"
cp "$HERE/guest_runner.py" "$HERE/services.sh" "$INIT/files/"
cp "$HERE/../sentry_binds.py" "$INIT/files/sentry_binds.py"
printf '%s' "$TESTS" > "$INIT/tests"
cp "$INIT/tests" "$INIT/files/tests"
if [[ -r /etc/services ]]; then cp /etc/services "$INIT/files/services"; else : > "$INIT/files/services"; fi
{
  echo "kernel $(sha256sum < "$KERNEL" | cut -d' ' -f1)"
  echo "sentry $(sha256sum < "$INIT/files/agentrun-sentry" | cut -d' ' -f1)"
} > "$REPORT/digests"

LOCK_EXPORT=""
[[ $LOCK_ORDER == no ]] || LOCK_EXPORT="export AGENTRUN_SENTRY_LOCK_ORDER_LOG=/res/lock-order.log"
cat > "$INIT/files/guest.sh" <<EOF
#!/bin/bash
# Inside the guest: set it up as a container on Docker's default bridge, run the suite, power off.
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
mkdir -p /dev/pts /dev/shm
mount -t devpts devpts /dev/pts
mount -t tmpfs -o mode=1777 tmpfs /dev/shm
ln -sfn /proc/self/fd /dev/fd
ln -sfn /proc/self/fd/0 /dev/stdin
ln -sfn /proc/self/fd/1 /dev/stdout
ln -sfn /proc/self/fd/2 /dev/stderr
mount -t tmpfs tmpfs /run
mkdir -p /run/sentry-root
mount -t tmpfs -o size=8g,mode=1777 tmpfs /tmp
hostname runtime-tests
printf '127.0.0.1\tlocalhost\truntime-tests\n::1\tlocalhost\tip6-localhost\tip6-loopback\n' > /etc/hosts
[[ -s /etc/services ]] || cp /sentry/services /etc/services
echo 'nameserver 10.0.2.3' > /etc/resolv.conf
ip link set lo up
sysctl -qw net.ipv6.conf.eth0.accept_dad=0
ip link set eth0 up
ip addr add 10.0.2.15/24 dev eth0
ip route add default via 10.0.2.2 dev eth0
mkdir -p /res
mount /dev/vdb /res
ulimit -n 65536
$LOCK_EXPORT
echo guest-ready
echo "=== MODE $MODES \$(date +%T)"
bash /sentry/services.sh && python3 /sentry/guest_runner.py $MODES $JOBS $UNIT_SECONDS "\$(cat /sentry/tests)" $RERUN
echo "RUNNER_EXIT \$?"
umount /res
echo GUEST_DONE
sync
echo o > /proc/sysrq-trigger
sleep 30
EOF
chmod 755 "$INIT/files/guest.sh"
cat > "$INIT/init" <<'EOF'
#!/bin/busybox sh
/bin/busybox --install -s /bin
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
mount /dev/vda /mnt || { echo "init: cannot mount the root"; poweroff -f; }
mkdir -p /mnt/sentry
cp -a /files/. /mnt/sentry/
umount /proc /sys /dev 2> /dev/null
exec switch_root /mnt /sentry/guest.sh
EOF
chmod 755 "$INIT/init"
(cd "$INIT" && find . | cpio -o -H newc --quiet | gzip -1) > "$REPORT/init.cpio.gz"

QEMU_PID=""
stop_qemu() { [[ -z $QEMU_PID ]] || kill "$QEMU_PID" 2> /dev/null || true; }
trap 'stop_qemu; exit 129' HUP
trap 'stop_qemu; exit 130' INT
trap 'stop_qemu; exit 143' TERM

for attempt in 1 2 3 4 5 6; do
  rm -f "$REPORT/root.qcow2" "$REPORT/res.ext4"
  qemu-img create -q -f qcow2 -F raw -b "$IMAGE" "$REPORT/root.qcow2"
  truncate -s 8G "$REPORT/res.ext4"
  mkfs.ext4 -q -F -L res "$REPORT/res.ext4"
  timeout 43200 qemu-system-x86_64 -M microvm,rtc=off,pcie=on -enable-kvm -cpu host -smp "$JOBS" -m "$MEMORY" \
    -nodefaults -no-user-config -nographic -no-reboot -serial stdio \
    -kernel "$KERNEL" -initrd "$REPORT/init.cpio.gz" \
    -append "console=ttyS0 rdinit=/init aspace=on ia32_emulation=off panic=1 oops=panic loglevel=5" \
    -drive "file=$REPORT/root.qcow2,format=qcow2,if=none,id=root,cache=unsafe" -device virtio-blk-pci,drive=root \
    -drive "file=$REPORT/res.ext4,format=raw,if=none,id=res,cache=unsafe" -device virtio-blk-pci,drive=res \
    -netdev user,id=net0,ipv6=off -device virtio-net-pci,netdev=net0 \
    < /dev/null > "$REPORT/run.log" 2>&1 &
  QEMU_PID=$!
  booted=no
  for _ in $(seq 18); do
    sleep 5
    if grep -aq 'guest-ready' "$REPORT/run.log"; then booted=yes; break; fi
    kill -0 "$QEMU_PID" 2> /dev/null || break
  done
  if [[ $booted == yes ]]; then
    wait "$QEMU_PID" || true
    QEMU_PID=""
    mkdir -p "$REPORT/res"
    debugfs -R "rdump / $REPORT/res" "$REPORT/res.ext4" > /dev/null 2>&1 || true
    grep -aE '^(runtime|first pass|recorded) ' "$REPORT/run.log" || true
    kernel_fault
    grep -aq 'GUEST_DONE' "$REPORT/run.log" || { echo "the guest did not finish its suite" >&2; exit 4; }
    grep -aq '^RUNNER_EXIT 0' "$REPORT/run.log" ||
      { echo "the runner failed: $(grep -a 'RUNNER_EXIT' "$REPORT/run.log" | tr -d '\r' | paste -sd ' ')" >&2; exit 5; }
    exit 0
  fi
  stop_qemu
  wait "$QEMU_PID" 2> /dev/null || true
  QEMU_PID=""
  kernel_fault
  cp "$REPORT/run.log" "$REPORT/run.attempt-$attempt.log"
  echo "the boot hung on attempt $attempt" >&2
done
exit 3
