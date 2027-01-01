#!/usr/bin/env bash
# Build and install the host kernel of a PVM host.
#
# A PVM host gives its guests a /dev/kvm through kvm_pvm, a KVM module that
# runs a guest with shadow paging where the CPU offers the host no hardware
# virtualization, as on a cloud VM without nested virtualization. kvm_pvm is
# not in mainline Linux: the host runs a kernel built from a commit of
# virt-pvm/linux, and its guests run a kernel built from the same commit
# (scripts/guest/build-kernel.sh --recipe pvm-x86_64).
#
# build-kernel  On a build machine: fetch the pinned commit, configure it from a
#               base configuration with kvm_pvm, kvm_intel and kvm_amd as
#               modules, build it, and write a tarball of the kernel and its
#               modules.
#               The kernel's release names the commit, so the kernels of two
#               commits install side by side.
# install       On the host, as root: install the tarball's kernel, load
#               kvm_pvm at every boot and keep the hardware KVM modules from
#               loading, add the boot arguments a PVM host needs, and make the
#               kernel the default boot entry. It uses update-initramfs and
#               update-grub, so it runs on Debian and Ubuntu hosts only. It
#               does not reboot.
#
# After the reboot, scripts/doctor.sh checks the host.
set -euo pipefail

usage() {
  cat >&2 <<'USAGE'
usage: scripts/pvm-host.sh build-kernel --work-dir DIR [--base-config FILE] [--jobs N]
       scripts/pvm-host.sh install --kernel TARBALL [--pti-off]

build-kernel writes DIR/pvm-host-RELEASE.tar.gz and prints its path. It keeps
the source in DIR/linux, which the guest kernel's build takes as --source, and
leaves about 6 GiB in DIR. The base
configuration is the build machine's own (/boot/config-$(uname -r)) unless
--base-config names another: give the host's own where the two differ.

install refuses a host whose kernel runs KPTI, which kvm_pvm refuses, unless
--pti-off turns it off at boot: the host then runs without its Meltdown
mitigation on a CPU that Meltdown affects.
USAGE
  exit "${1:-2}"
}

fail() {
  echo "FAIL  $*" >&2
  exit 1
}

command="${1:-}"
case "${command}" in
  build-kernel|install) shift ;;
  -h|--help) usage 0 ;;
  *) usage ;;
esac

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/guest/pvm-source.sh
. "${here}/guest/pvm-source.sh"

work_dir=""
base_config="/boot/config-$(uname -r)"
jobs="$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 1)"
kernel=""
pti_off=0
while (($# > 0)); do
  case "$1" in
    --work-dir) work_dir="${2:-}"; shift 2 ;;
    --base-config) base_config="${2:-}"; shift 2 ;;
    --jobs) jobs="${2:-}"; shift 2 ;;
    --kernel) kernel="${2:-}"; shift 2 ;;
    --pti-off) pti_off=1; shift ;;
    -h|--help) usage 0 ;;
    *) usage ;;
  esac
done

# A release this script builds: the kernel's version, then -pvm- and the first
# twelve digits of the commit. install removes and replaces only the files of
# such a release.
release_pattern='^[0-9]+\.[0-9]+(\.[0-9]+)?-pvm-[0-9a-f]{12}$'

build_kernel() {
  [[ -n "${work_dir}" ]] || usage
  [[ "${jobs}" =~ ^[1-9][0-9]*$ ]] || fail "--jobs takes a positive number"
  [[ -f "${base_config}" ]] || fail "no base configuration at ${base_config}: give --base-config"
  local tool
  for tool in git make gcc flex bison bc perl tar; do
    command -v "${tool}" >/dev/null || fail "the kernel build needs ${tool}"
  done
  base_config="$(cd "$(dirname "${base_config}")" && pwd)/$(basename "${base_config}")"
  mkdir -p "${work_dir}"
  work_dir="$(cd "${work_dir}" && pwd)"

  local source_dir="${work_dir}/linux" build="${work_dir}/build"
  fetch_pvm_source "${source_dir}"
  # The objects lie beside the source, which stays clean for the guest kernel's build.
  mkdir -p "${build}"
  local local_version="-pvm-${PVM_COMMIT:0:12}"
  kmake() { make --silent -C "${source_dir}" O="${build}" LOCALVERSION="${local_version}" "$@"; }

  cp "${base_config}" "${build}/.config"
  # The distribution's trusted keys and module signing need keys the build
  # machine does not hold. Debug information and Rust only lengthen the build.
  # The release carries the commit through LOCALVERSION, so the automatic
  # suffix adds nothing.
  "${source_dir}/scripts/config" --file "${build}/.config" \
    --set-str SYSTEM_TRUSTED_KEYS "" --set-str SYSTEM_REVOCATION_KEYS "" \
    --disable SYSTEM_REVOCATION_LIST --disable MODULE_SIG --disable MODULE_SIG_ALL \
    --disable DEBUG_INFO --disable DEBUG_INFO_DWARF5 --disable DEBUG_INFO_BTF \
    --enable DEBUG_INFO_NONE --disable RUST \
    --module KVM --module KVM_INTEL --module KVM_AMD --module KVM_PVM \
    --set-str LOCALVERSION "" --disable LOCALVERSION_AUTO
  kmake olddefconfig
  grep -q '^CONFIG_KVM_PVM=m$' "${build}/.config" || fail "commit ${PVM_COMMIT} configures no kvm_pvm module"

  kmake -j "${jobs}" bzImage modules
  local release
  release="$(kmake kernelrelease)"
  [[ "${release}" =~ ${release_pattern} ]] || fail "the kernel's release is ${release}, not one of the form VERSION${local_version}"

  local stage="${work_dir}/stage"
  rm -rf "${stage}"
  mkdir -p "${stage}/boot" "${stage}/modules" "${stage}/root"
  kmake -j "${jobs}" INSTALL_MOD_PATH="${stage}/root" INSTALL_MOD_STRIP=1 modules_install
  local modules
  modules="$(find "${stage}/root" -mindepth 3 -maxdepth 4 -type d -path "*/modules/${release}" -print -quit)"
  [[ -n "${modules}" ]] || fail "modules_install wrote no modules of ${release}"
  rm -f "${modules}/build" "${modules}/source"
  mv "${modules}" "${stage}/modules/${release}"
  rm -rf "${stage}/root"
  cp "${build}/arch/x86/boot/bzImage" "${stage}/boot/vmlinuz-${release}"
  cp "${build}/System.map" "${stage}/boot/System.map-${release}"
  cp "${build}/.config" "${stage}/boot/config-${release}"

  local tarball="${work_dir}/pvm-host-${release}.tar.gz"
  tar -C "${stage}" -czf "${tarball}.part" boot modules
  mv -f "${tarball}.part" "${tarball}"
  rm -rf "${stage}"
  echo "${tarball}"
}

# The id of the grub menu entry that boots RELEASE, with the id of its submenu
# before it where the entry is in one.
grub_entry() { # grub_entry <grub.cfg> <release>
  local entry submenu
  entry="$(grep -m 1 -o "'gnulinux-${2//./\\.}-advanced-[^']*'" "$1" | tr -d "'")"
  [[ -n "${entry}" ]] || return 1
  submenu="$(grep -m 1 -o "'gnulinux-advanced-[^']*'" "$1" | tr -d "'")"
  if [[ -n "${submenu}" ]]; then echo "${submenu}>${entry}"; else echo "${entry}"; fi
}

install_kernel() {
  [[ -n "${kernel}" && -f "${kernel}" ]] || fail "--kernel takes the tarball build-kernel wrote"
  ((EUID == 0)) || fail "install runs as root"
  local tool
  for tool in tar depmod update-initramfs update-grub grub-set-default; do
    command -v "${tool}" >/dev/null || fail "install needs ${tool}, which a Debian or Ubuntu host has; on another distribution install the tarball's kernel and set its boot with that distribution's tools"
  done

  # kvm_pvm refuses to load while KPTI is on. A CPU that Meltdown does not
  # affect runs without KPTI already.
  local meltdown
  meltdown="$(cat /sys/devices/system/cpu/vulnerabilities/meltdown 2>/dev/null || true)"
  if [[ "${meltdown}" == "Mitigation: PTI" ]] && ((pti_off == 0)); then
    fail "this CPU is affected by Meltdown and the kernel runs KPTI, which kvm_pvm refuses; --pti-off boots without it, if the host's tenants accept that exposure"
  fi

  local unpacked release
  unpacked="$(mktemp -d)"
  # shellcheck disable=SC2064 # the directory is known now
  trap "rm -rf '${unpacked}'" EXIT
  tar -C "${unpacked}" -xzf "${kernel}"
  release="$(find "${unpacked}/modules" -mindepth 1 -maxdepth 1 -type d -printf '%f\n' 2>/dev/null)"
  [[ "${release}" =~ ${release_pattern} && -f "${unpacked}/boot/vmlinuz-${release}" ]] \
    || fail "${kernel} is not a tarball that build-kernel wrote"

  if [[ "$(uname -r)" == "${release}" ]]; then
    echo "this host runs ${release}: its kernel and modules stay as they are"
  else
    local file
    for file in vmlinuz System.map config; do
      install -m 0644 "${unpacked}/boot/${file}-${release}" "/boot/${file}-${release}"
    done
    # Copied into place rather than unpacked over /: tar replaces a symbolic
    # link /lib -> usr/lib with a directory of its own.
    mkdir -p /lib/modules
    rm -rf "/lib/modules/${release}"
    cp -a "${unpacked}/modules/${release}" "/lib/modules/${release}"
    depmod -a "${release}"
  fi

  cat > /etc/modules-load.d/agentrun-pvm.conf <<'CONF'
# Written by scripts/pvm-host.sh: this host serves /dev/kvm with kvm_pvm.
kvm_pvm
CONF
  cat > /etc/modprobe.d/agentrun-pvm.conf <<'CONF'
# Written by scripts/pvm-host.sh. KVM takes one vendor module at a time: with
# kvm_intel or kvm_amd loaded, a modprobe of kvm_pvm succeeds and loads nothing.
blacklist kvm_intel
blacklist kvm_amd
CONF
  local arguments="nokaslr"
  # Only where the CPU says the erratum KVM's NX huge page mitigation guards
  # against cannot occur: elsewhere a guest could take the host down.
  if [[ "$(cat /sys/devices/system/cpu/vulnerabilities/itlb_multihit 2>/dev/null)" == "Not affected" ]]; then
    arguments+=" kvm.nx_huge_pages=never"
  else
    echo "this CPU does not report itlb_multihit=Not affected: KVM keeps its NX huge page mitigation"
  fi
  ((pti_off == 0)) || arguments+=" pti=off"
  mkdir -p /etc/default/grub.d
  cat > /etc/default/grub.d/90-agentrun-pvm.cfg <<CONF
# Written by scripts/pvm-host.sh. kvm_pvm refuses to load while KASLR
# randomizes the kernel's memory layout, or while KPTI is on. With
# nx_huge_pages=never, where this CPU allows it, KVM builds no NX-huge-page
# recovery thread for each VM.
GRUB_CMDLINE_LINUX="\${GRUB_CMDLINE_LINUX} ${arguments}"
GRUB_DEFAULT=saved
CONF

  # The initramfs carries the module configuration written above.
  if [[ -f "/boot/initrd.img-${release}" ]]; then
    update-initramfs -u -k "${release}"
  else
    update-initramfs -c -k "${release}"
  fi
  update-grub
  local entry
  entry="$(grub_entry /boot/grub/grub.cfg "${release}")" \
    || fail "update-grub wrote no entry for ${release} to /boot/grub/grub.cfg"
  grub-set-default "${entry}"
  echo "installed ${release} as the default boot entry, booted with ${arguments}"
  echo "reboot the host, then run scripts/doctor.sh, and agentrund --setup-host as on every node"
}

case "${command}" in
  build-kernel) build_kernel ;;
  install) install_kernel ;;
esac
