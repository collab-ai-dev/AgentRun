#!/usr/bin/env bash
# Boot one QEMU guest with gVisor's syscall-test binaries and a results disk, and run every case
# in each mode given, in turn: natively, or each case in a fresh sentry.
#
# The guest is a microvm with PCI disks: the root image (a qcow2 overlay over the raw ext4 image),
# the tests' image (read-only, at /gv) and an 8 GiB results disk (at /res). A busybox initramfs
# copies the sentry and the runner into the root and switches to it; guest.sh sets the guest up,
# prints guest-ready, runs guest_runner.py, prints GUEST_DONE and powers off. The host reads the
# results disk back with debugfs.
#
# The report directory holds run.log (the console), exit-status (written as this script ends,
# 129/130/143 on HUP/INT/TERM), digests (the kernel and the sentry the guest ran), init/ (with the
# filter file `binaries`, empty for a whole run), init.cpio.gz, root.qcow2, res.ext4 and res/.
#
# Exit status: 0 the suite ran; 2 usage; 3 the guest never booted (6 attempts); 4 the guest did not
# finish its cases; 6 the guest's kernel reported a fault. The guest's markers (guest-ready,
# GUEST_DONE) count anywhere in a console line: kernel output may share it.
set -euo pipefail
export LC_ALL=C

KERNEL_FAULT='(^|\[ *[0-9]+\.[0-9]+\](\[ *[CT][0-9]+\])? )(Kernel panic|Oops:|BUG:|WARNING: CPU:|general protection fault|KASAN:|Call Trace:)'

usage() {
  cat >&2 <<'EOF'
usage: run.sh --image GV_EXT4 --kernel BZIMAGE --sentry BINARY --rootfs IMAGE --busybox BINARY
              --report-dir DIR [options]

  --image FILE         the tests' image (gv.ext4 from build.sh), mounted read-only at /gv
  --kernel FILE        the guest kernel (bzImage) with the switcher
  --sentry FILE        the static sentry (the build with report-refused-calls for a gate's run)
  --rootfs FILE        the guest's raw ext4 root image (bash, python3 and ip)
  --busybox FILE       a static busybox for the initramfs
  --report-dir DIR     where the run leaves its files
  --modes MODES        native, sentry, or a comma list run in turn in one guest (default
                       native,sentry). One mode a guest is advised, as the gate's runs do: the
                       cases of one mode can change the guest that the other then runs in
  --jobs N             vCPUs and workers (default 32)
  --case-seconds N     a case's limit in the first pass (default 60)
  --binaries REGEX     only the binaries that match (a gate's run takes none)
  --lock-order         the sentry writes its lock-order record to /res/lock-order.log
EOF
  exit 2
}

IMAGE="" KERNEL="" SENTRY="" ROOTFS="" BUSYBOX="" REPORT="" MODES=native,sentry JOBS=32 CASE_SECONDS=60 BINARIES=""
LOCK_ORDER=no
while (($#)); do
  case $1 in
    --image) IMAGE=${2:-}; shift 2 || usage ;;
    --kernel) KERNEL=${2:-}; shift 2 || usage ;;
    --sentry) SENTRY=${2:-}; shift 2 || usage ;;
    --rootfs) ROOTFS=${2:-}; shift 2 || usage ;;
    --busybox) BUSYBOX=${2:-}; shift 2 || usage ;;
    --report-dir) REPORT=${2:-}; shift 2 || usage ;;
    --modes) MODES=${2:-}; shift 2 || usage ;;
    --jobs) JOBS=${2:-}; shift 2 || usage ;;
    --case-seconds) CASE_SECONDS=${2:-}; shift 2 || usage ;;
    --binaries) BINARIES=${2:-}; shift 2 || usage ;;
    --lock-order) LOCK_ORDER=yes; shift ;;
    -h | --help) usage ;;
    *) echo "run.sh: unknown argument $1" >&2; usage ;;
  esac
done
[[ -n $IMAGE && -n $KERNEL && -n $SENTRY && -n $ROOTFS && -n $BUSYBOX && -n $REPORT ]] ||
  { echo "run.sh: --image, --kernel, --sentry, --rootfs, --busybox and --report-dir are required" >&2; usage; }
MODE_LIST=""
IFS=, read -r -a mode_words <<< "$MODES"
for m in "${mode_words[@]}"; do
  [[ $m == native || $m == sentry ]] && [[ " $MODE_LIST " != *" $m "* ]] ||
    { echo "run.sh: --modes is native, sentry or a comma list of both" >&2; usage; }
  MODE_LIST+="${MODE_LIST:+ }$m"
done
[[ -n $MODE_LIST && $MODES != *, && $MODES != ,* ]] ||
  { echo "run.sh: --modes is native, sentry or a comma list of both" >&2; usage; }
[[ $JOBS =~ ^[1-9][0-9]*$ && $CASE_SECONDS =~ ^[1-9][0-9]*$ ]] || { echo "run.sh: counts are positive integers" >&2; usage; }
for f in "$IMAGE" "$KERNEL" "$SENTRY" "$ROOTFS" "$BUSYBOX"; do
  [[ -f $f ]] || { echo "run.sh: no file $f" >&2; exit 2; }
done
IMAGE=$(realpath -e "$IMAGE") KERNEL=$(realpath -e "$KERNEL") ROOTFS=$(realpath -e "$ROOTFS")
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

# The initramfs: busybox, the sentry and the runner, then the root's switch.
INIT=$REPORT/init
rm -rf "$INIT" "$REPORT/res"
mkdir -p "$INIT/bin" "$INIT/files" "$INIT/dev" "$INIT/proc" "$INIT/sys" "$INIT/mnt"
cp "$BUSYBOX" "$INIT/bin/busybox"
cp "$SENTRY" "$INIT/files/agentrun-sentry"
cp "$HERE/guest_runner.py" "$INIT/files/guest_runner.py"
cp "$HERE/../sentry_binds.py" "$INIT/files/sentry_binds.py"
printf '%s' "$BINARIES" > "$INIT/binaries"
cp "$INIT/binaries" "$INIT/files/binaries"
{
  echo "kernel $(sha256sum < "$KERNEL" | cut -d' ' -f1)"
  echo "sentry $(sha256sum < "$INIT/files/agentrun-sentry" | cut -d' ' -f1)"
} > "$REPORT/digests"

LOCK_EXPORT=""
[[ $LOCK_ORDER == no ]] || LOCK_EXPORT="export AGENTRUN_SENTRY_LOCK_ORDER_LOG=/res/lock-order.log"
cat > "$INIT/files/guest.sh" <<EOF
#!/bin/bash
# Inside the guest: set it up, run the cases, record, power off.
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
hostname gvisor-tests
ip link set lo up
ip link set eth0 up
ip addr add 10.0.2.15/24 dev eth0
sysctl -qw net.ipv4.ping_group_range="0 2147483647"
sysctl -qw fs.protected_hardlinks=1
sysctl -qw fs.protected_symlinks=1
mkdir -p /gv /res
mount -o ro /dev/vdb /gv
mount /dev/vdc /res
ulimit -n 65536
$LOCK_EXPORT
echo guest-ready
for m in $MODE_LIST; do
  echo "=== MODE \$m \$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  python3 /sentry/guest_runner.py "\$m" $JOBS $CASE_SECONDS "\$(cat /sentry/binaries)"
done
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

# A fresh overlay and results disk for each attempt: a boot that hung leaves nothing behind.
fresh_disks() {
  rm -f "$REPORT/root.qcow2" "$REPORT/res.ext4"
  qemu-img create -q -f qcow2 -F raw -b "$ROOTFS" "$REPORT/root.qcow2"
  truncate -s 8G "$REPORT/res.ext4"
  mkfs.ext4 -q -F -L res "$REPORT/res.ext4"
}

QEMU_PID=""
stop_qemu() { [[ -z $QEMU_PID ]] || kill "$QEMU_PID" 2> /dev/null || true; }
trap 'stop_qemu; exit 129' HUP
trap 'stop_qemu; exit 130' INT
trap 'stop_qemu; exit 143' TERM

for attempt in 1 2 3 4 5 6; do
  fresh_disks
  timeout 14400 qemu-system-x86_64 -M microvm,rtc=off,pcie=on -enable-kvm -cpu host -smp "$JOBS" -m 32768 \
    -nodefaults -no-user-config -nographic -no-reboot -serial stdio \
    -kernel "$KERNEL" -initrd "$REPORT/init.cpio.gz" \
    -append "console=ttyS0 rdinit=/init aspace=on ia32_emulation=off panic=1 oops=panic loglevel=5" \
    -drive "file=$REPORT/root.qcow2,format=qcow2,if=none,id=root,cache=unsafe" -device virtio-blk-pci,drive=root \
    -drive "file=$IMAGE,format=raw,if=none,id=gv,readonly=on" -device virtio-blk-pci,drive=gv \
    -drive "file=$REPORT/res.ext4,format=raw,if=none,id=res,cache=unsafe" -device virtio-blk-pci,drive=res \
    -netdev user,id=net0,restrict=on -device virtio-net-pci,netdev=net0 \
    < /dev/null > "$REPORT/run.log" 2>&1 &
  QEMU_PID=$!
  booted=no
  for _ in $(seq 12); do
    sleep 5
    if grep -aq 'guest-ready' "$REPORT/run.log"; then booted=yes; break; fi
    kill -0 "$QEMU_PID" 2> /dev/null || break
  done
  if [[ $booted == yes ]]; then
    qemu_rc=0
    wait "$QEMU_PID" || qemu_rc=$?
    QEMU_PID=""
    mkdir -p "$REPORT/res"
    debugfs -R "rdump / $REPORT/res" "$REPORT/res.ext4" > /dev/null 2>&1 || true
    grep -aE '^(cases|recorded) ' "$REPORT/run.log" || true
    kernel_fault
    grep -aq 'GUEST_DONE' "$REPORT/run.log" ||
      { echo "the guest did not finish its cases (qemu rc=$qemu_rc)" >&2; exit 4; }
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
