#!/usr/bin/env bash
# The host side of a census run: stage the workloads and the binaries, boot one QEMU guest with an
# outbound network, copy its results disk out, and name a fault of its kernel.
#
# The guest is a microvm with PCI disks: the root (a qcow2 overlay over the census image, which is
# never written) and a fresh 4 GiB results disk. A busybox initramfs copies everything staged under
# init/sentry to /sentry in the root and switches to /sentry/guest.sh, which runs each workload
# natively and in the sentry and powers off. compare.py judges the results.
#
# The report directory holds run.log (the console, then "qemu rc=N" after a boot), exit-status
# (written as this script ends; 129, 130 and 143 on HUP, INT and TERM), digests (`<name> <SHA-256>`
# of the kernel, the sentry, the fuzzer and the OCI runtime), init/, init.cpio.gz, root.qcow2,
# res.ext4 and res/ (meta, results.tsv, out/). A run overwrites its report directory's init/,
# overlay and results.
#
# The default list is every staged workload in the order `ls` prints the script names (".sh" kept,
# in the caller's locale; the regression's driver runs in the C locale), the fuzz last. The guest
# keeps state from one workload to the next, so the order is part of what a run checks.
#
# Exit status: 0 the guest finished; 2 usage or a missing input; 3 the guest never booted (six
# attempts); 4 the guest did not finish; 6 the guest's kernel reported a fault (never retried).
set -euo pipefail

KERNEL_FAULT='(^|\[ *[0-9]+\.[0-9]+\](\[ *[CT][0-9]+\])? )(Kernel panic|Oops:|BUG:|WARNING: CPU:|general protection fault|KASAN:|Call Trace:)'

usage() {
  cat >&2 <<'EOF'
usage: scripts/sentry-census/run.sh --image CENSUS_EXT4 --kernel BZIMAGE --sentry BINARY
                                    --busybox BINARY --report-dir DIR [options]

  --image FILE            the census image (build-image.sh), the root under a qcow2 overlay
  --kernel FILE           the guest kernel (bzImage) with the switcher
  --sentry FILE           the static sentry under test
  --busybox FILE          a static busybox for the initramfs
  --report-dir DIR        where the run leaves its files
  --workloads "NAME..."   the workloads, in order (default: every w/*.sh and --extra script, fuzz last)
  --modes LIST            native,sentry (default), native or sentry
  --rounds N              1
  --fuzzer FILE           the dispatch fuzzer, which the workload fuzz needs
  --fuzz-seconds N        120: the fuzz's own time, within --workload-seconds
  --fuzz-seed N           the fuzz's seed (default: the guest's clock)
  --oci FILE              the OCI runtime, at /sentry/agentrun-sentry-oci
  --oci-assets FILE       what the drill of a CRI pod reads (scripts/guest/build-oci-drill-assets.sh)
  --workload-seconds N    900: one run's time limit, the fuzz's too
  --proxy URL             http_proxy and https_proxy of the guest
  --no-proxy HOSTS        more hosts of no_proxy, comma separated
  --extra DIR             DIR/*.sh: added workloads, each replacing one of the same name; what they read is
                          DIR/files, at /sentry/files. The OCI runtime's drills: scripts/sentry-census/oci
  --cpus N                4 vCPUs
  --memory-mib N          8192 (also --memory N)
  --one-user              the census of a tenant with no root (--tenant-user 1000:1000)
  --nas-tools DIR         rclone and fusermount3 for the workloads of binds=nas
EOF
  exit 2
}
fail() { echo "run.sh: $*" >&2; exit 2; }

IMAGE="" KERNEL="" SENTRY="" BUSYBOX="" REPORT="" WORKLOADS="" MODES=native,sentry ROUNDS=1 FUZZER=""
FUZZ_SECONDS=120 FUZZ_SEED="" OCI="" OCI_ASSETS="" WORKLOAD_SECONDS=900 PROXY="" NO_PROXY_HOSTS="" EXTRA="" CPUS=4
MEMORY_MIB=8192 ONE_USER=no NAS_DIR="" LOCK_ORDER=no
while (($#)); do
  case $1 in
    --image) IMAGE=${2:-}; shift 2 || usage ;;
    --kernel) KERNEL=${2:-}; shift 2 || usage ;;
    --sentry) SENTRY=${2:-}; shift 2 || usage ;;
    --busybox) BUSYBOX=${2:-}; shift 2 || usage ;;
    --report-dir) REPORT=${2:-}; shift 2 || usage ;;
    --workloads) WORKLOADS=${2:-}; shift 2 || usage ;;
    --modes) MODES=${2:-}; shift 2 || usage ;;
    --rounds) ROUNDS=${2:-}; shift 2 || usage ;;
    --fuzzer) FUZZER=${2:-}; shift 2 || usage ;;
    --fuzz-seconds) FUZZ_SECONDS=${2:-}; shift 2 || usage ;;
    --fuzz-seed) FUZZ_SEED=${2:-}; shift 2 || usage ;;
    --oci) OCI=${2:-}; shift 2 || usage ;;
    --oci-assets) OCI_ASSETS=${2:-}; shift 2 || usage ;;
    --workload-seconds) WORKLOAD_SECONDS=${2:-}; shift 2 || usage ;;
    --proxy) PROXY=${2:-}; shift 2 || usage ;;
    --no-proxy) NO_PROXY_HOSTS=${2:-}; shift 2 || usage ;;
    --extra) EXTRA=${2:-}; shift 2 || usage ;;
    --cpus) CPUS=${2:-}; shift 2 || usage ;;
    --memory-mib | --memory) MEMORY_MIB=${2:-}; shift 2 || usage ;;
    --one-user) ONE_USER=yes; shift ;;
    --nas-tools) NAS_DIR=${2:-}; shift 2 || usage ;;
    # A sentry built with its lock-order record writes it to the results disk.
    --lock-order) LOCK_ORDER=yes; shift ;;
    -h | --help) usage ;;
    *) echo "run.sh: unknown argument $1" >&2; usage ;;
  esac
done
[[ -n $IMAGE && -n $KERNEL && -n $SENTRY && -n $BUSYBOX && -n $REPORT ]] ||
  { echo "run.sh: --image, --kernel, --sentry, --busybox and --report-dir are required" >&2; usage; }
# The modes run in the order given.
[[ $MODES =~ ^(native|sentry|native,sentry|sentry,native)$ ]] ||
  { echo "run.sh: --modes is native, sentry or both, comma separated" >&2; usage; }
for n in "$ROUNDS" "$FUZZ_SECONDS" "$WORKLOAD_SECONDS" "$CPUS" "$MEMORY_MIB"; do
  [[ $n =~ ^[1-9][0-9]*$ ]] || { echo "run.sh: $n is not a positive integer" >&2; usage; }
done
[[ -z $FUZZ_SEED || $FUZZ_SEED =~ ^[0-9]+$ ]] || { echo "run.sh: --fuzz-seed is a number" >&2; usage; }
for f in "$IMAGE" "$KERNEL" "$SENTRY" "$BUSYBOX" ${FUZZER:+"$FUZZER"} ${OCI:+"$OCI"} ${OCI_ASSETS:+"$OCI_ASSETS"}; do
  [[ -f $f ]] || fail "no file $f"
done
[[ -z $EXTRA || -d $EXTRA ]] || fail "no directory $EXTRA"
if [[ -n $NAS_DIR ]] && ! [[ -x $NAS_DIR/rclone && -x $NAS_DIR/fusermount3 ]]; then
  echo "--nas-tools needs rclone and fusermount3" >&2
  exit 2
fi
for tool in qemu-system-x86_64 qemu-img mkfs.ext4 debugfs cpio gzip; do
  command -v "$tool" > /dev/null || fail "the host lacks $tool"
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

# ---------------------------------------------------------------- staging

INIT=$REPORT/init
S=$INIT/sentry
rm -rf "$INIT" "$REPORT/res" "$REPORT"/run.attempt-*.log
mkdir -p "$INIT/bin" "$INIT/dev" "$INIT/proc" "$INIT/sys" "$INIT/mnt" "$S/w"
cp "$BUSYBOX" "$INIT/bin/busybox"
chmod 755 "$INIT/bin/busybox"
cp "$HERE"/w/*.sh "$S/w/"
cp "$HERE"/w/*.c "$S/w/"
if [[ -n $EXTRA ]]; then
  compgen -G "$EXTRA/*.sh" > /dev/null || fail "$EXTRA holds no *.sh"
  cp "$EXTRA"/*.sh "$S/w/"
  [[ ! -d $EXTRA/files ]] || cp -R "$EXTRA/files" "$S/files"
fi
if [[ -z $WORKLOADS ]]; then
  # Every workload in the order of `ls` over the script names, the fuzz last.
  WORKLOADS=$(cd "$S/w" && ls -- *.sh | sed -e 's/\.sh$//' -e '/^fuzz$/d' | tr '\n' ' ')
  [[ ! -f $S/w/fuzz.sh ]] || WORKLOADS="${WORKLOADS}fuzz"
fi
WORKLOADS=$(echo $WORKLOADS)
# The fuzz runs within one run's limit: its own time must leave room for its start and end.
[[ " $WORKLOADS " != *" fuzz "* ]] || ((FUZZ_SECONDS < WORKLOAD_SECONDS)) ||
  fail "--fuzz-seconds ($FUZZ_SECONDS) must be below --workload-seconds ($WORKLOAD_SECONDS)"
for name in $WORKLOADS; do
  [[ -f $S/w/$name.sh ]] || fail "no workload $name"
  [[ $name != fuzz || -n $FUZZER ]] || fail "the workload fuzz needs --fuzzer"
done
cp "$SENTRY" "$S/agentrun-sentry"
[[ -z $FUZZER ]] || cp "$FUZZER" "$S/agentrun-sentry-fuzz"
[[ -z $OCI ]] || cp "$OCI" "$S/agentrun-sentry-oci"
if [[ -n $OCI_ASSETS ]]; then
  mkdir -p "$S/files"
  cp "$OCI_ASSETS" "$S/files/oci-assets.tar"
fi
chmod 755 "$S"/agentrun-sentry*
NAS_TOOLS=""
if [[ -n $NAS_DIR ]]; then
  mkdir -p "$S/nas"
  cp "$NAS_DIR/rclone" "$NAS_DIR/fusermount3" "$S/nas/"
  chmod 755 "$S/nas/rclone" "$S/nas/fusermount3"
  NAS_TOOLS=$(sha256sum < "$NAS_DIR/rclone" | cut -c1-16)
fi
cp "$HERE/guest.sh" "$S/guest.sh"
cp "$HERE/../sentry-binds.sh" "$S/sentry-binds.sh"
chmod 755 "$S/guest.sh"
{
  echo "kernel $(sha256sum < "$KERNEL" | cut -d' ' -f1)"
  echo "sentry $(sha256sum < "$S/agentrun-sentry" | cut -d' ' -f1)"
  [[ -z $FUZZER ]] || echo "fuzzer $(sha256sum < "$S/agentrun-sentry-fuzz" | cut -d' ' -f1)"
  [[ -z $OCI ]] || echo "oci $(sha256sum < "$S/agentrun-sentry-oci" | cut -d' ' -f1)"
} > "$REPORT/digests"
SENTRY_MD5=$(md5sum < "$S/agentrun-sentry" | cut -d' ' -f1)
for v in WORKLOADS MODES ROUNDS WORKLOAD_SECONDS LOCK_ORDER FUZZ_SECONDS FUZZ_SEED PROXY NO_PROXY_HOSTS \
  ONE_USER NAS_TOOLS SENTRY_MD5; do
  printf '%s=%q\n' "$v" "${!v}"
done > "$S/params"

cat > "$INIT/init" <<'EOF'
#!/bin/busybox sh
/bin/busybox --install -s /bin
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
mount /dev/vda /mnt || { echo "init: cannot mount the root"; poweroff -f; }
rm -rf /mnt/sentry
mkdir -p /mnt/sentry
cp -a /sentry/. /mnt/sentry/
umount /proc /sys /dev 2> /dev/null
exec switch_root /mnt /sentry/guest.sh
EOF
chmod 755 "$INIT/init"
(cd "$INIT" && find . | cpio -o -H newc --quiet | gzip -1) > "$REPORT/init.cpio.gz"

# Every listed workload in every mode, even where a header narrows the modes; the round more of a
# workload that reaches the network is not budgeted.
modes_count=$(tr ',' '\n' <<< "$MODES" | wc -l)
GUEST_SECONDS=$(( (WORKLOAD_SECONDS * modes_count * $(wc -w <<< "$WORKLOADS") + FUZZ_SECONDS) * ROUNDS + 600 ))
echo "census: $(wc -w <<< "$WORKLOADS") workloads, modes $MODES, $ROUNDS rounds, at most $GUEST_SECONDS s"

# ---------------------------------------------------------------- the guest

# A fresh overlay and results disk for each attempt: a boot that hung leaves nothing behind.
fresh_disks() {
  rm -f "$REPORT/root.qcow2" "$REPORT/res.ext4"
  qemu-img create -q -f qcow2 -F raw -b "$IMAGE" "$REPORT/root.qcow2"
  truncate -s 4G "$REPORT/res.ext4"
  mkfs.ext4 -q -F -L res "$REPORT/res.ext4"
}

QEMU_PID=""
stop_qemu() {
  [[ -z $QEMU_PID ]] && return 0
  kill "$QEMU_PID" 2> /dev/null || true
  wait "$QEMU_PID" 2> /dev/null || true
  QEMU_PID=""
}
trap 'stop_qemu; exit 129' HUP
trap 'stop_qemu; exit 130' INT
trap 'stop_qemu; exit 143' TERM

for attempt in 1 2 3 4 5 6; do
  fresh_disks
  timeout "$GUEST_SECONDS" qemu-system-x86_64 -M microvm,rtc=off,pcie=on -enable-kvm -cpu host \
    -smp "$CPUS" -m "$MEMORY_MIB" -nodefaults -no-user-config -nographic -no-reboot -serial stdio \
    -kernel "$KERNEL" -initrd "$REPORT/init.cpio.gz" \
    -append "console=ttyS0 rdinit=/init aspace=on ia32_emulation=off panic=1 oops=panic loglevel=5" \
    -drive "file=$REPORT/root.qcow2,format=qcow2,if=none,id=root,cache=unsafe" -device virtio-blk-pci,drive=root \
    -drive "file=$REPORT/res.ext4,format=raw,if=none,id=res,cache=unsafe" -device virtio-blk-pci,drive=res \
    -netdev user,id=net0 -device virtio-net-pci,netdev=net0 \
    < /dev/null > "$REPORT/run.log" 2>&1 &
  QEMU_PID=$!
  booted=no
  for _ in $(seq 18); do
    sleep 5
    # Anywhere in a line: a kernel message that shares the console line does not hide it.
    if grep -aq 'guest-ready' "$REPORT/run.log"; then booted=yes; break; fi
    kill -0 "$QEMU_PID" 2> /dev/null || break
  done
  if [[ $booted == yes ]]; then
    qemu_rc=0
    wait "$QEMU_PID" || qemu_rc=$?
    QEMU_PID=""
    echo "qemu rc=$qemu_rc" >> "$REPORT/run.log"
    rm -rf "$REPORT/res"
    mkdir "$REPORT/res"
    debugfs -R "rdump / $REPORT/res" "$REPORT/res.ext4" > /dev/null 2>&1 || true
    grep -a '^=== RESULT' "$REPORT/run.log" || true
    kernel_fault
    grep -aq 'GUEST_DONE' "$REPORT/run.log" ||
      { echo "the guest did not finish its list (qemu rc=$qemu_rc)" >&2; exit 4; }
    exit 0
  fi
  stop_qemu
  kernel_fault
  cp "$REPORT/run.log" "$REPORT/run.attempt-$attempt.log"
  echo "the boot hung on attempt $attempt" >&2
done
echo "the guest never booted" >&2
exit 3
