#!/usr/bin/env bash
# Run a VM on a bare-metal Linux/KVM host that stands for a cloud VM without
# nested virtualization: its CPU hides the host's hardware virtualization
# (VT-x or AMD-V) and five-level paging, so a node in it runs only on a PVM
# host kernel. The same VM can show the hardware virtualization instead, to
# compare PVM with nested virtualization on one machine. The bare-metal host's
# own kernel does not change.
#
# prepare  Writes the VM into DIR: a copy-on-write root disk over a cloud
#          image, a sparse data disk that the first boot formats as ext4, the
#          file system a node is qualified on, an SSH key for root, and the
#          host directories the VM mounts at their own paths over virtiofs.
# start    Starts the VM in the background and waits until it answers SSH;
#          on its first boot, until cloud-init has configured it.
# stop     Shuts the VM down.
# ssh      Runs a command in the VM as root, or a shell.
#
# The VM reaches the network through QEMU's user-mode network, with an IPv6
# prefix of its own, and the host forwards a loopback port to its SSH. The
# first boot reads its configuration from DIR/seed, which QEMU presents as a
# FAT disk labelled cidata, cloud-init's NoCloud source.
set -euo pipefail

usage() {
  cat >&2 <<'USAGE'
usage: scripts/pvm-sim-host.sh prepare --dir DIR [--image FILE|URL] [--root-gib N]
         [--data-gib N] [--data-mount PATH] [--share PATH[:ro]]...
       scripts/pvm-sim-host.sh start --dir DIR [--mode pvm|vtx] [--cpus N]
         [--memory-gib N] [--ssh-port PORT] [--tsc-khz KHZ]
       scripts/pvm-sim-host.sh stop --dir DIR
       scripts/pvm-sim-host.sh ssh --dir DIR [-- COMMAND...]

prepare takes a cloud image of a Debian or Ubuntu release with cloud-init, a
qcow2 or raw file or a URL to download it from; the default is Ubuntu 26.04's.
--share mounts a host directory in the VM at the same path, read-only with :ro;
give it once for each directory.

start runs the VM with --mode pvm (the default, hardware virtualization hidden)
or vtx (shown). --tsc-khz sets the TSC frequency the VM's CPU reports.
USAGE
  exit "${1:-2}"
}

fail() {
  echo "FAIL  $*" >&2
  exit 1
}

command="${1:-}"
case "${command}" in
  prepare|start|stop|ssh) shift ;;
  -h|--help) usage 0 ;;
  *) usage ;;
esac

dir=""
image=https://cloud-images.ubuntu.com/resolute/current/resolute-server-cloudimg-amd64.img
root_gib=60
data_gib=200
data_mount=/data
shares=()
mode=pvm
cpus=16
memory_gib=32
ssh_port=2222
tsc_khz=""
ssh_command=()
while (($# > 0)); do
  case "$1" in
    --dir) dir="${2:-}"; shift 2 ;;
    --image) image="${2:-}"; shift 2 ;;
    --root-gib) root_gib="${2:-}"; shift 2 ;;
    --data-gib) data_gib="${2:-}"; shift 2 ;;
    --data-mount) data_mount="${2:-}"; shift 2 ;;
    --share) shares+=("${2:-}"); shift 2 ;;
    --mode) mode="${2:-}"; shift 2 ;;
    --cpus) cpus="${2:-}"; shift 2 ;;
    --memory-gib) memory_gib="${2:-}"; shift 2 ;;
    --ssh-port) ssh_port="${2:-}"; shift 2 ;;
    --tsc-khz) tsc_khz="${2:-}"; shift 2 ;;
    --) shift; ssh_command=("$@"); break ;;
    -h|--help) usage 0 ;;
    *) usage ;;
  esac
done
number() { # number <option> <value>
  [[ "$2" =~ ^[1-9][0-9]*$ ]] || fail "$1 takes a positive number, not '$2'"
}
# A path that goes unquoted into QEMU's options, the VM's fstab and its
# first-boot commands.
plain_path() { # plain_path <option> <path>
  [[ "$2" =~ ^/[A-Za-z0-9._/+-]*$ && "$2" != *..* ]] \
    || fail "$1 takes an absolute path of letters, digits and ._/+-, not '$2'"
}

[[ -n "${dir}" ]] || usage
[[ "${command}" != prepare ]] || mkdir -p "${dir}"
[[ -d "${dir}" ]] || fail "--dir ${dir} is not a directory"
dir="$(cd "${dir}" && pwd)"
plain_path --dir "${dir}"

ssh_options=()
load_ssh_options() {
  local port
  port="$(cat "${dir}/ssh-port" 2>/dev/null)" || fail "the VM of ${dir} has not started"
  ssh_options=(-i "${dir}/id" -p "${port}" -o BatchMode=yes -o ConnectTimeout=5
    -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR)
}

run_in_vm() {
  load_ssh_options
  ssh "${ssh_options[@]}" root@127.0.0.1 "$@"
}

# The pid in FILE, where that process still runs the program NAME.
live_pid() { # live_pid <file> <name>
  local pid
  pid="$(cat "$1" 2>/dev/null)" || return 1
  [[ "${pid}" =~ ^[0-9]+$ ]] || return 1
  [[ "$(ps -o comm= -p "${pid}" 2>/dev/null)" == "$2"* ]] || return 1
  echo "${pid}"
}

qemu_pid() {
  live_pid "${dir}/qemu.pid" qemu-system
}

prepare_vm() {
  [[ ! -e "${dir}/root.qcow2" ]] || fail "${dir} holds a VM already; remove the directory to prepare it again"
  number --root-gib "${root_gib}"
  number --data-gib "${data_gib}"
  plain_path --data-mount "${data_mount}"
  local tool
  for tool in qemu-img ssh-keygen; do
    command -v "${tool}" >/dev/null || fail "prepare needs ${tool}"
  done
  local share path access
  for share in ${shares[@]+"${shares[@]}"}; do
    path="${share%:ro}"
    plain_path --share "${path}"
    [[ -d "${path}" ]] || fail "--share ${path} is not a directory"
  done

  local base
  if [[ "${image}" =~ ^https?:// ]]; then
    base="${dir}/base.img"
    curl -fL --retry 3 --progress-bar -o "${base}.part" "${image}"
    mv -f "${base}.part" "${base}"
  else
    [[ -f "${image}" ]] || fail "--image ${image} is not a file"
    base="$(cd "$(dirname "${image}")" && pwd)/$(basename "${image}")"
  fi
  local format
  format="$(qemu-img info "${base}" | awk -F': ' '$1 == "file format" { print $2 }')"
  [[ "${format}" == qcow2 || "${format}" == raw ]] || fail "${image} is a ${format:-unknown} image, not qcow2 or raw"

  ssh-keygen -q -t ed25519 -N "" -C "pvm-sim-host" -f "${dir}/id"
  qemu-img create -q -f qcow2 -F "${format}" -b "${base}" "${dir}/root.qcow2" "${root_gib}G"
  truncate -s "${data_gib}G" "${dir}/data.raw"

  # The first boot formats the data disk, the second virtio disk, and mounts
  # each share at its own path. cloud-init runs these once for the instance.
  local tag index=0 mounts=""
  : > "${dir}/shares"
  for share in ${shares[@]+"${shares[@]}"}; do
    path="${share%:ro}"
    access=rw
    [[ "${share}" == "${path}" ]] || access=ro
    tag="share${index}"
    index=$((index + 1))
    printf '%s %s %s\n' "${tag}" "${path}" "${access}" >> "${dir}/shares"
    local options=defaults,nofail
    [[ "${access}" == rw ]] || options=ro,${options}
    mounts+="  - [sh, -c, \"mkdir -p ${path} && echo '${tag} ${path} virtiofs ${options} 0 0' >> /etc/fstab && mount ${path}\"]"$'\n'
  done
  mkdir -p "${dir}/seed"
  cat > "${dir}/seed/meta-data" <<META
instance-id: pvm-sim-$(basename "${dir}")
local-hostname: pvm-sim
META
  cat > "${dir}/seed/user-data" <<USER
#cloud-config
disable_root: false
ssh_pwauth: false
users:
  - name: root
    ssh_authorized_keys:
      - $(cat "${dir}/id.pub")
growpart: {mode: auto, devices: ["/"]}
fs_setup:
  - {device: /dev/vdb, filesystem: ext4, label: agentrun-data, partition: none}
mounts:
  - [/dev/vdb, ${data_mount}, ext4, "noatime,nofail", "0", "2"]
runcmd:
${mounts:-  - [true]}
USER
  echo "prepared ${dir}"
}

virtiofsd_binary() {
  local candidate
  for candidate in "$(command -v virtiofsd 2>/dev/null)" /usr/libexec/virtiofsd /usr/lib/qemu/virtiofsd; do
    [[ -n "${candidate}" && -x "${candidate}" ]] && { echo "${candidate}"; return; }
  done
  fail "a share needs virtiofsd, and the host has none"
}

stop_virtiofsd() {
  local pid_file pid
  for pid_file in "${dir}"/vfs-*.pid; do
    [[ -e "${pid_file}" ]] || continue
    if pid="$(live_pid "${pid_file}" virtiofsd)"; then kill "${pid}" 2>/dev/null || true; fi
    rm -f "${pid_file}"
  done
}

wait_for_ssh() { # wait_for_ssh <seconds>
  local deadline=$((SECONDS + $1))
  until run_in_vm true 2>/dev/null; do
    qemu_pid >/dev/null || fail "the VM stopped; read ${dir}/console.log"
    ((SECONDS < deadline)) || fail "the VM did not answer SSH within $1 s; read ${dir}/console.log"
    sleep 2
  done
}

start_vm() {
  [[ -f "${dir}/root.qcow2" && -d "${dir}/seed" ]] || fail "${dir} holds no VM: run prepare first"
  local pid
  if pid="$(qemu_pid)"; then fail "the VM of ${dir} runs already (pid ${pid})"; fi
  number --cpus "${cpus}"
  number --memory-gib "${memory_gib}"
  number --ssh-port "${ssh_port}"
  [[ -z "${tsc_khz}" ]] || number --tsc-khz "${tsc_khz}"
  [[ -e /dev/kvm ]] || fail "this host has no /dev/kvm"
  command -v qemu-system-x86_64 >/dev/null || fail "start needs qemu-system-x86_64"

  local feature
  case "$(awk -F': ' '$1 ~ /^vendor_id/ { print $2; exit }' /proc/cpuinfo)" in
    GenuineIntel) feature=vmx ;;
    AuthenticAMD) feature=svm ;;
    *) fail "this host's CPU is neither Intel's nor AMD's" ;;
  esac
  grep -qw "${feature}" /proc/cpuinfo || fail "this host's CPU offers no ${feature}"
  local cpu="host,-la57"
  case "${mode}" in
    pvm) cpu+=",-${feature}" ;;
    vtx) ;;
    *) fail "--mode is pvm or vtx, not '${mode}'" ;;
  esac
  [[ -z "${tsc_khz}" ]] || cpu+=",tsc-frequency=${tsc_khz}000"

  # Each share is served by a virtiofsd of its own, which ends when the VM
  # does. vhost-user needs the VM's memory shared with it.
  local fs_args=() tag path access socket virtiofsd=""
  stop_virtiofsd
  while read -r tag path access; do
    [[ -n "${tag}" ]] || continue
    [[ -n "${virtiofsd}" ]] || virtiofsd="$(virtiofsd_binary)"
    socket="${dir}/vfs-${tag}.sock"
    rm -f "${socket}"
    local readonly=()
    [[ "${access}" == rw ]] || readonly=(--readonly)
    setsid "${virtiofsd}" --shared-dir="${path}" --socket-path="${socket}" --cache=auto \
      --sandbox=namespace "${readonly[@]}" > "${dir}/vfs-${tag}.log" 2>&1 < /dev/null &
    echo $! > "${dir}/vfs-${tag}.pid"
    local tries=50
    until [[ -S "${socket}" ]]; do
      ((tries-- > 0)) || { stop_virtiofsd; fail "virtiofsd made no socket for ${path}; read ${dir}/vfs-${tag}.log"; }
      sleep 0.1
    done
    fs_args+=(-chardev "socket,id=fs-${tag},path=${socket}"
      -device "vhost-user-fs-pci,chardev=fs-${tag},tag=${tag}")
  done < "${dir}/shares"

  # The root disk is the first virtio disk and the data disk the second, which
  # the first boot formats as /dev/vdb.
  if ! qemu-system-x86_64 -name "pvm-sim-$(basename "${dir}")" -machine q35,accel=kvm \
    -cpu "${cpu}" -smp "${cpus}" -m "${memory_gib}G" \
    -object "memory-backend-memfd,id=mem,size=${memory_gib}G,share=on" -numa node,memdev=mem \
    -drive "file=${dir}/root.qcow2,if=virtio,cache=none,aio=native" \
    -drive "file=${dir}/data.raw,if=virtio,format=raw,cache=none,aio=native" \
    -drive "if=virtio,readonly=on,driver=vvfat,dir=${dir}/seed,label=cidata" \
    -netdev "user,id=net0,ipv6-prefix=fd00:1234::,ipv6-prefixlen=64,hostfwd=tcp:127.0.0.1:${ssh_port}-:22" \
    -device virtio-net-pci,netdev=net0 \
    "${fs_args[@]}" \
    -display none -serial "file:${dir}/console.log" \
    -monitor "unix:${dir}/monitor.sock,server,nowait" \
    -daemonize -pidfile "${dir}/qemu.pid"; then
    stop_virtiofsd
    fail "QEMU did not start the VM"
  fi
  echo "${ssh_port}" > "${dir}/ssh-port"
  pid="$(qemu_pid)" || fail "QEMU started no VM; read ${dir}/console.log"
  echo "started the VM of ${dir} in ${mode} mode, pid ${pid}, SSH on 127.0.0.1:${ssh_port}"

  if [[ -e "${dir}/configured" ]]; then
    wait_for_ssh 300
  else
    wait_for_ssh 900
    local status=0
    run_in_vm cloud-init status --wait > /dev/null || status=$?
    # cloud-init exits 2 for a configuration it applied with recoverable errors.
    ((status == 0 || status == 2)) || fail "cloud-init failed in the VM: run cloud-init status --long there"
    ((status == 0)) || echo "WARN  cloud-init applied its configuration with recoverable errors: run cloud-init status --long in the VM"
    touch "${dir}/configured"
  fi
  run_in_vm uname -r | sed 's/^/kernel: /'
}

stop_vm() {
  local pid
  if ! pid="$(qemu_pid)"; then
    stop_virtiofsd
    echo "the VM of ${dir} does not run"
    return
  fi
  run_in_vm systemctl poweroff 2>/dev/null || true
  local deadline=$((SECONDS + 120))
  while kill -0 "${pid}" 2>/dev/null && ((SECONDS < deadline)); do
    sleep 1
  done
  if kill -0 "${pid}" 2>/dev/null; then
    echo "WARN  the VM did not power off within 120 s: QEMU is ended"
    kill "${pid}"
    deadline=$((SECONDS + 10))
    while kill -0 "${pid}" 2>/dev/null && ((SECONDS < deadline)); do
      sleep 1
    done
  fi
  stop_virtiofsd
  rm -f "${dir}/qemu.pid"
  echo "stopped the VM of ${dir}"
}

ssh_vm() {
  qemu_pid >/dev/null || fail "the VM of ${dir} does not run"
  load_ssh_options
  exec ssh "${ssh_options[@]}" root@127.0.0.1 "${ssh_command[@]}"
}

case "${command}" in
  prepare) prepare_vm ;;
  start) start_vm ;;
  stop) stop_vm ;;
  ssh) ssh_vm ;;
esac
