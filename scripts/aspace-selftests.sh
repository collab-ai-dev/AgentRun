#!/usr/bin/env bash
# Boots a guest kernel on the self-tests of its address-space switcher.
#
#   aspace-selftests.sh --firecracker BINARY --kernel VMLINUX
#       [--busybox BINARY] [--report-dir DIR] [--seconds N]
#
# The 13 programs are built from the kernel patch of this tree, statically, and lie in the initramfs
# of a Firecracker guest of 4 vCPUs and 2 GiB with no disk. They run in three boots: all of them with
# the switcher on and 32-bit calls off; the smoke program alone with 32-bit calls on, where the
# switcher must make no address space (left out on a kernel built without them); and the smoke program
# alone with the switcher off, where its device must be absent.
#
# A boot passes when it reaches the end of its list within --seconds (900), each program of it ends
# with 0, no line tells a failure, and the kernel reports no fault of its own. A kernel whose
# configuration, VMLINUX.config or `config` beside it, has no switcher is refused.
#
# Judged by its exit status: 0 when every boot passed, 1 when one failed, 2 for a wrong call or a
# missing precondition. Needs /dev/kvm, gcc with the static C library, make, cpio and git. Starts no
# node; keeps each console in the report directory.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 2

usage() {
  echo "usage: aspace-selftests.sh --firecracker BINARY --kernel VMLINUX [--busybox BINARY] [--report-dir DIR] [--seconds N]" >&2
  exit 2
}
refuse() { echo "aspace-selftests: $*" >&2; exit 2; }

firecracker=""
kernel=""
busybox="$(command -v busybox || true)"
report_dir=""
seconds=900
while (( $# > 0 )); do
  [[ -n "${2:-}" ]] || usage
  case "$1" in
    --firecracker) firecracker="$2" ;;
    --kernel) kernel="$2" ;;
    --busybox) busybox="$2" ;;
    --report-dir) report_dir="$2" ;;
    --seconds) seconds="$2" ;;
    *) usage ;;
  esac
  shift 2
done
[[ -n "${firecracker}" && -n "${kernel}" ]] || usage
[[ "${seconds}" =~ ^[1-9][0-9]*$ ]] || usage
[[ -x "${firecracker}" ]] || refuse "no Firecracker at ${firecracker}"
[[ -f "${kernel}" ]] || refuse "no kernel at ${kernel}"
[[ -r /dev/kvm && -w /dev/kvm ]] || refuse "/dev/kvm cannot be opened"
for tool in gcc readelf make cpio git timeout; do
  command -v "${tool}" > /dev/null || refuse "${tool} is not on PATH"
done
[[ -x "${busybox}" ]] || refuse "no busybox; name a static one with --busybox"
if readelf -l "${busybox}" | grep -q INTERP; then refuse "${busybox} is not static: the guest has no library"; fi

config="${kernel}.config"
[[ -f "${config}" ]] || config="$(dirname "${kernel}")/config"
[[ -f "${config}" ]] || refuse "neither ${kernel}.config nor a config beside it says how the kernel was built"
for option in ASPACE_SWITCHER DEVTMPFS FUSE_FS MEMCG BLK_DEV_INITRD; do
  grep -qx "CONFIG_${option}=y" "${config}" || refuse "the kernel has no CONFIG_${option}=y (${config})"
done

work="$(mktemp -d)" || refuse "no temporary directory"
trap 'rm -rf "${work}"' EXIT
if [[ -z "${report_dir}" ]]; then
  report_dir="$(mktemp -d /tmp/aspace-selftests.XXXXXX)" || refuse "no report directory"
else
  mkdir -p "${report_dir}" || refuse "no report directory ${report_dir}"
fi

# The programs and the interface header, which the patch adds as whole files.
patch="$(pwd)/upstream/patches/linux/0003-add-the-address-space-switcher.patch"
tests=tools/testing/selftests/aspace
mkdir "${work}/tree" "${work}/root"
(cd "${work}/tree" && GIT_CEILING_DIRECTORIES="${work}" git apply --whitespace=nowarn \
  --include="${tests}/*" --include='include/uapi/linux/aspace.h' "${patch}") \
  || refuse "the patch's files could not be taken out of ${patch}"
make -C "${work}/tree/${tests}" OUTPUT="${work}/programs" > "${report_dir}/build.log" 2>&1 \
  || refuse "the programs do not build: $(grep -m1 -i error "${report_dir}/build.log"); see ${report_dir}/build.log"

programs=(smoke hardening elf memory abi teardown fuzz io atomic page control lifecycle pressure)
mkdir "${work}/root/bin" "${work}/root/proc" "${work}/root/sys" "${work}/root/dev" "${work}/root/tmp"
cp "${busybox}" "${work}/root/bin/busybox"
for program in "${programs[@]}" hello; do
  cp "${work}/programs/${program}" "${work}/root/${program}" || refuse "the build made no ${program}"
done
cat > "${work}/root/init" <<INIT
#!/bin/busybox sh
/bin/busybox --install -s /bin
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
# 200 threads of one program hold 16 spaces each.
ulimit -n 65536
run() { # <name told> <program> [<argument>]
  name="\$1"; shift
  echo "=== RUN \$name"
  "\$@"
  echo "=== RESULT \$name \$?"
}
words=" \$(cat /proc/cmdline) "
case "\$words" in
  *" aspace=on "*)
    case "\$words" in
      *" ia32_emulation=on "*) run /smoke-ia32 /smoke ia32 ;;
      *)
        for program in ${programs[*]}; do
          if [ "\$program" = elf ]; then run /elf /elf /hello; else run "/\$program" "/\$program"; fi
        done ;;
    esac ;;
  *) run /smoke-disabled /smoke disabled ;;
esac
echo TESTS_DONE
reboot -f
INIT
chmod 0755 "${work}/root/init"
(cd "${work}/root" && find . | cpio -o -H newc --quiet) > "${work}/initrd" || refuse "no initramfs could be made"

failed=0
# One boot; the results are those of the programs that it must run.
boot() { # <name> <kernel words> <result...>
  local name="$1" words="$2" console="${report_dir}/$1.log" began=${SECONDS} why="" result told
  shift 2
  cat > "${work}/${name}.json" <<JSON
{
  "boot-source": {
    "kernel_image_path": "$(readlink -f "${kernel}")",
    "initrd_path": "${work}/initrd",
    "boot_args": "console=ttyS0 reboot=k panic=1 pci=off rdinit=/init ${words}"
  },
  "drives": [],
  "machine-config": {"vcpu_count": 4, "mem_size_mib": 2048}
}
JSON
  timeout --kill-after=10 "${seconds}" "${firecracker}" --no-api --config-file "${work}/${name}.json" \
    < /dev/null > "${console}" 2>&1
  told="$(tr -d '\r' < "${console}")"
  if ! grep -q "TESTS_DONE" <<< "${told}"; then
    why="it did not reach the end of its list within ${seconds} s"
  elif grep -qE "^FAIL|FAIL line" <<< "${told}"; then
    why="$(grep -m1 -E "^FAIL|FAIL line" <<< "${told}")"
  elif grep -qE "BUG:|WARNING:|KASAN:|possible circular|Kernel panic" <<< "${told}"; then
    why="$(grep -m1 -E "BUG:|WARNING:|KASAN:|possible circular|Kernel panic" <<< "${told}")"
  elif [[ "$(grep -c "=== RESULT " <<< "${told}")" != $# ]]; then
    why="$(grep -c "=== RESULT " <<< "${told}") programs told a result, not $#"
  else
    for result in "$@"; do
      grep -q "=== RESULT ${result} 0\$" <<< "${told}" \
        || why="$(grep -m1 "=== RESULT ${result} " <<< "${told}" || echo "${result} told no result")"
    done
  fi
  if [[ -n "${why}" ]]; then
    echo "FAIL the boot ${name}: ${why}; see ${console}"
    failed=1
  else
    echo "PASS the boot ${name}: $# of $# programs, $(grep -c "^PASS" <<< "${told}") cases, $(( SECONDS - began )) s"
  fi
}

boot switcher-on "aspace=on ia32_emulation=off" "${programs[@]/#//}"
if grep -qx "CONFIG_IA32_EMULATION=y" "${config}"; then
  boot calls-of-32-bit "aspace=on ia32_emulation=on" /smoke-ia32
else
  echo "SKIP the boot calls-of-32-bit: the kernel is built without them"
fi
boot switcher-off "ia32_emulation=off" /smoke-disabled
exit "${failed}"
