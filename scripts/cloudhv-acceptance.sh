#!/usr/bin/env bash
# The Cloud Hypervisor node drill, run as `cloudhv`, and as `cloudhv-served` with --served-root.
#
# Six claims:
#   1. the template's startup snapshot is prepared: a boot, then a snapshot the VMM makes in the
#      directory the node lends it;
#   2. a boot and a restore of each class answer an exec, and a file written in the guest reads
#      back;
#   3. each VMM runs as the account its process id gives it, with no capability and no_new_privs,
#      outside the host's network namespace, in a leaf of the node's tree held to a memory limit,
#      weighted by its vCPUs, or on idle CPU only for the best-effort class;
#   4. a best-effort sandbox's disk is held to its class's ceiling, at boot and at a restore;
#   5. a paused sandbox resumes with what its guest wrote before the pause;
#   6. a killed sandbox leaves no VMM and no run directory.
# With --served-root the root is also proved a local writer over a read-only device, where the node
# puts it on one: a root it kept on a file leaves the device's steps unported. With
# --virtiofsd the external vhost-user-fs steps of scripts/cloudhv-fs-lib.sh run too.
#
# Every step is a PASS or FAIL line of <report>/summary.txt and the last line is its RESULT. A
# failed step never stops the run; only a missing precondition does. The exit status is 1 when any
# step failed.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 1
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh
# shellcheck source=scripts/acceptance-env.sh
source scripts/acceptance-env.sh

usage() {
  cat >&2 <<'EOF'
usage: scripts/cloudhv-acceptance.sh --image FILE --mount DIR [options]

  --image FILE                scratch filesystem image to create; must not exist
  --mount DIR                 where it is mounted; absent or empty, at most 46 bytes, outside
                              /tmp and /var/tmp (native workers run with a private /tmp)
  --cloud-hypervisor BINARY   Cloud Hypervisor as install-cloud-hypervisor-build.sh published it
                              from this tree ($AGENTRUN_CLOUD_HYPERVISOR)
  --kernel KERNEL             the cloud-hypervisor recipe's published kernel
                              ($AGENTRUN_CLOUD_HYPERVISOR_KERNEL)
  --rootfs IMAGE              template image: a plain ext4 image that carries no agent ($AGENTRUN_ROOTFS)
  --probe-v4 HOST:PORT        a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V4)
  --probe-v6 [ADDR]:PORT      a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V6)
  --dns-resolver ADDR:PORT    a resolver reachable over UDP and TCP ($AGENTRUN_DNS_RESOLVER)
  --tools IMAGE               a prebuilt tools drive, IMAGE.manifest beside it; by default the
                              drill builds its own with the host's busybox
  --served-root               every start of the template on a served root (cloudhv-served)
  --virtiofsd BINARY          also run the external vhost-user-fs steps with this provider
  --size SIZE                 scratch filesystem size (8G)
  --port-base PORT            first of three loopback ports (2790 + 1000 x the slot)
  --report-dir DIR            summary, logs and configuration (mktemp -d /tmp/cloudhv-acceptance.XXXXXX)
  --no-build                  use the release binaries as they are
EOF
  exit 2
}

image=""
mount_dir=""
cloud_hv="${AGENTRUN_CLOUD_HYPERVISOR:-}"
kernel="${AGENTRUN_CLOUD_HYPERVISOR_KERNEL:-}"
rootfs="${AGENTRUN_ROOTFS:-}"
probe_v4="${AGENTRUN_PROBE_V4:-}"
probe_v6="${AGENTRUN_PROBE_V6:-}"
dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
tools=""
served_root=0
virtiofsd=""
size="8G"
port_base=""
report_dir=""
build=1

while (( $# > 0 )); do
  case "$1" in
    --image) (( $# >= 2 )) || usage; image="$2"; shift 2 ;;
    --mount) (( $# >= 2 )) || usage; mount_dir="$2"; shift 2 ;;
    --cloud-hypervisor) (( $# >= 2 )) || usage; cloud_hv="$2"; shift 2 ;;
    --kernel) (( $# >= 2 )) || usage; kernel="$2"; shift 2 ;;
    --rootfs) (( $# >= 2 )) || usage; rootfs="$2"; shift 2 ;;
    --probe-v4) (( $# >= 2 )) || usage; probe_v4="$2"; shift 2 ;;
    --probe-v6) (( $# >= 2 )) || usage; probe_v6="$2"; shift 2 ;;
    --dns-resolver) (( $# >= 2 )) || usage; dns_resolver="$2"; shift 2 ;;
    --tools) (( $# >= 2 )) || usage; tools="$2"; shift 2 ;;
    --served-root) served_root=1; shift ;;
    --virtiofsd) (( $# >= 2 )) || usage; virtiofsd="$2"; shift 2 ;;
    --size) (( $# >= 2 )) || usage; size="$2"; shift 2 ;;
    --port-base) (( $# >= 2 )) || usage; port_base="$2"; shift 2 ;;
    --report-dir) (( $# >= 2 )) || usage; report_dir="$2"; shift 2 ;;
    --no-build) build=0; shift ;;
    *) usage ;;
  esac
done

# One plane of the host, before anything else touches it; the ports move with the slot.
acc_slot_claim 1 || acc_die "no plane of this host could be claimed"
[[ -n "${port_base}" ]] || port_base="$(acc_slot_port 2790)"

for value in "${image}" "${mount_dir}" "${cloud_hv}" "${kernel}" "${rootfs}" \
  "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  [[ -n "${value}" ]] || usage
done
[[ "${port_base}" =~ ^[0-9]+$ ]] && (( 10#${port_base} > 0 && 10#${port_base} + 2 < 65536 )) || usage
port_base=$(( 10#${port_base} ))
# Native workers run with a private /tmp, and a unix socket path holds 107 bytes.
mount_dir="$(realpath -m "${mount_dir}")"
case "${mount_dir}" in
  /tmp | /tmp/* | /var/tmp | /var/tmp/*) usage ;;
esac
(( ${#mount_dir} <= 46 )) || usage
acc_args_checked

drill=cloudhv
(( served_root )) && drill=cloudhv-served
[[ -n "${report_dir}" ]] || report_dir="$(mktemp -d /tmp/cloudhv-acceptance.XXXXXX)"
acc_report_init "${report_dir}"

node_port="${port_base}"
ingress_port=$(( port_base + 1 ))
transport_port=$(( port_base + 2 ))
endpoint="http://127.0.0.1:${node_port}"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"
secrets="${mount_dir}/secrets"
config_dir="${mount_dir}/config"
node_toml="${config_dir}/node.toml"
data_dir="${mount_dir}/node"
vms_dir="${data_dir}/vms"

# What the drill compares against: each VMM's account is the base plus its process id; the OOM
# scores of the two classes; the kernel command line.
account_base=1879048192
ls_oom=500  be_oom=900
# The best-effort class's disk ceiling, the class drill's own: per vCPU, with its burst. A write
# that is timed under it lasts this long past the burst.
be_disk_mib_per_sec=8  be_burst_secs=1  be_write_secs=3
# Why a root stands on no device under --served-root.
no_served_root="the node starts a template of its own file only over images it holds decoded, as a delta over a file: no root backing was opened"
boot_args="console=off reboot=k panic=1 i8042.dumbkbd no_timer_check noreplace-smp raid=noautodetect audit=0 quiet"

host_tools=(curl openssl python3 fuser ss mount df)
[[ -n "${tools}" ]] || host_tools+=(busybox cargo readelf mkfs.erofs fsck.erofs)
acc_require_host "${host_tools[@]}"
acc_require_cloud_hypervisor "${cloud_hv}" "${kernel}" || acc_die "the Cloud Hypervisor and kernel pair is not this tree's"
cloud_hv="${ACC_CLOUD_HYPERVISOR:-$(readlink -f "${cloud_hv}")}"
kernel="${ACC_CLOUD_HYPERVISOR_KERNEL:-$(readlink -f "${kernel}")}"
[[ -z "${tools}" ]] || acc_require_file "--tools" "${tools}"
acc_require_file "--rootfs" "${rootfs}"
acc_require_socket_fit "${mount_dir}"
if [[ -n "${virtiofsd}" ]]; then
  [[ -x "${virtiofsd}" ]] || acc_die "--virtiofsd ${virtiofsd} is not executable"
  # shellcheck source=scripts/cloudhv-fs-lib.sh
  source scripts/cloudhv-fs-lib.sh
  fs_check_kernel "${kernel}"
fi

for port in "${node_port}" "${ingress_port}" "${transport_port}"; do
  acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
done
for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  acc_reachable "${target}" || acc_die "${target} is not reachable; creates would be refused"
done

# The last lines of a log, as plain text.
chv_tail() { # <log> <lines>
  acc_log_plain "$1" 2>/dev/null | tail -n "$2" | tr '\n' ' '
}

if (( build )); then
  if ! cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-cli \
    > "${report_dir}/build.log" 2>&1; then
    acc_die "release build failed: $(tail -n 3 "${report_dir}/build.log" | tr '\n' ' ')"
  fi
fi

teardown() {
  if [[ -n "${virtiofsd}" ]]; then
    acc_stop fs-holder
    acc_stop fs-reader
  fi
  acc_stop_checked node
  acc_kill_on_scratch "${cloud_hv}"
  [[ -z "${virtiofsd}" ]] || acc_stop fs-backend
  acc_close_backings "${mount_dir}/run"
  acc_stop_checked node-remote
  acc_stop_checked node-net
  [[ -d "${mount_dir}/config" ]] && cp -r "${mount_dir}/config" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${cloud_hv}" ${virtiofsd:+"${virtiofsd}"}
  acc_cgroup_tree_destroy "${report_dir}/node.log"
  acc_native_net_destroy "${report_dir}/node.log"
  acc_result "${drill} acceptance" "${report_dir}"
  exit $?
}

# A run that dies before it made the scratch has nothing to tear down.
acc_scratch_create "${image}" "${mount_dir}" "${size}" || acc_die "cannot make the scratch filesystem ${image} at ${mount_dir}"
trap teardown EXIT

# Every VMM's account passes through the data directory to its run directory.
chmod 0711 "${mount_dir}"
mkdir -p "${data_dir}" "${mount_dir}/artifacts" "${secrets}" "${config_dir}"
chmod 0700 "${secrets}"

# The runtime profile's AGENTRUN_CONFIG names another deployment's node.
if ! env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR="${data_dir}" \
  AGENTRUN_ARTIFACT_ROOT="${mount_dir}/artifacts" scripts/doctor.sh > "${report_dir}/doctor.log" 2>&1; then
  acc_die "scripts/doctor.sh failed: $(grep -E '^FAIL' "${report_dir}/doctor.log" | tr '\n' ' ')"
fi

# The user's image, copied sparse and read-only; its digest is checked again at the very end.
image_sha256="$(sha256sum "${rootfs}" | cut -d' ' -f1)"
cp --sparse=always "${rootfs}" "${mount_dir}/rootfs.ext4" && chmod 0444 "${mount_dir}/rootfs.ext4" \
  || acc_die "cannot copy ${rootfs} onto the scratch"
[[ "$(sha256sum "${mount_dir}/rootfs.ext4" | cut -d' ' -f1)" == "${image_sha256}" ]] \
  || acc_die "the copy of ${rootfs} is not its bytes"

# The tools drive, built here with the host's own busybox: its attestation records the busybox's
# digest, and the guest kernel carries the virtio-fs driver, so the build takes neither.
if [[ -z "${tools}" ]]; then
  mkdir -p "${mount_dir}/build"
  if ! CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${PWD}/target}" scripts/guest/build-tools-drive.sh \
    --arch "$(uname -m)" --out "${mount_dir}/build/tools.erofs" --busybox "$(command -v busybox)" \
    --work "${mount_dir}/build/tools.work" > "${report_dir}/tools-build.log" 2>&1; then
    acc_die "the tools drive did not build: $(tail -n 3 "${report_dir}/tools-build.log" | tr '\n' ' ')"
  fi
  tools="${mount_dir}/build/tools.erofs"
fi
acc_stage_tools "${tools}" "${mount_dir}" || acc_die "cannot stage the tools drive ${tools}"
tools="${ACC_TOOLS:-${tools}}"
for name in admin-token control-token tenant-token ingress-forwarding-key; do
  acc_secret "${secrets}/${name}"
done
cp deploy/deny.always.example "${config_dir}/deny.always"

# The shipped example names a production host: a TLS identity, its disks as volumes, a host
# reserve larger than a scratch, its own paths and addresses. This node serves cleartext on
# loopback and keeps everything it writes on its scratch.
chv_fit_node_file() { # <node file>
  local file="$1"
  acc_toml_set "${file}" api transport '"loopback-cleartext"'
  acc_toml_set "${file}" api advertise "\"127.0.0.1:${node_port}\""
  acc_toml_drop "${file}" tls
  acc_toml_set "${file}" network.ingress transport '"loopback-cleartext"'
  acc_toml_drop "${file}" network.ingress.tls
  : > "${config_dir}/internal-allow.list"
  acc_toml_set "${file}" network internal_allow_file "\"${config_dir}/internal-allow.list\""
  acc_toml_set "${file}" network.audit file "\"${mount_dir}/run/net/egress-audit.jsonl\""
  acc_toml_drop "${file}" capacity.disk.volumes
  acc_toml_set "${file}" capacity.disk node_reserve_mib 0
  acc_toml_set "${file}" hydration dirs '[]'
  acc_toml_set "${file}" remote_block sparse_cache_dir "\"${data_dir}/sparse-chunks\""
  acc_toml_set "${file}" remote_block.range_provider bind_addr "\"127.0.0.1:${transport_port}\""
  acc_toml_drop "${file}" artifact_storage.origin
}

# The example carries the Cloud Hypervisor table commented out, beside the backend's other keys:
# its header and keys are uncommented in place, so a key of it can be set and a file that drifted
# fails here by name.
chv_cloud_hv_table() { # <node file>
  local file="$1" count
  count="$(grep -cxF '# [vmm.cloud_hv]' "${file}")"
  [[ "${count}" == 1 ]] || acc_die "${file} does not carry the commented [vmm.cloud_hv] table exactly once (${count})"
  python3 -I - "${file}" <<'PY' || acc_die "cannot uncomment [vmm.cloud_hv] in ${file}"
import re
import sys

path = sys.argv[1]
with open(path, encoding="utf-8") as handle:
    lines = handle.read().split("\n")
out, inside = [], False
for line in lines:
    if line == "# [vmm.cloud_hv]":
        out.append("[vmm.cloud_hv]")
        inside = True
        continue
    if inside and re.match(r"^# [a-z_]+ = ", line):
        out.append(line[2:])
        continue
    inside = False
    out.append(line)
with open(path, "w", encoding="utf-8") as handle:
    handle.write("\n".join(out))
PY
}

cp deploy/agentrund.example.toml "${node_toml}"
chv_fit_node_file "${node_toml}"
chv_cloud_hv_table "${node_toml}"
acc_node_dirs "${node_toml}" "${data_dir}"
acc_toml_set "${node_toml}" node run_dir "\"${mount_dir}/run\""
acc_toml_set "${node_toml}" api listen "\"127.0.0.1:${node_port}\""
acc_toml_set "${node_toml}" vmm backend '"cloud-hv"'
acc_toml_set "${node_toml}" vmm.cloud_hv binary "\"$(readlink -f "${cloud_hv}")\""
acc_toml_set "${node_toml}" vmm.cloud_hv kernel "\"$(readlink -f "${kernel}")\""
acc_toml_set "${node_toml}" vmm.cloud_hv boot_args "\"${boot_args}\""
acc_toml_set "${node_toml}" vmm tools_drive "\"$(readlink -f "${tools}")\""
acc_toml_set "${node_toml}" snapshot mode '"full"'
# The sockets that the external vhost-user-fs steps name: a node mounts no other path of its host.
acc_toml_set "${node_toml}" mounts host_paths \
  "[\"${mount_dir}/fs/backend.sock\", \"${mount_dir}/fs/absent.sock\", \"${mount_dir}/fs/silent.sock\"]"
printf '\n[classes.best_effort.limits]\ndisk_mib_per_sec = %s\nburst_secs = %s\n' \
  "${be_disk_mib_per_sec}" "${be_burst_secs}" >> "${node_toml}"
# No stock: claim 6 means something only when no VMM waits ready.
acc_toml_set "${node_toml}" pool.process low_watermark 0
acc_toml_set "${node_toml}" pool.process high_watermark 0
acc_toml_set "${node_toml}" artifact_storage root "\"${mount_dir}/artifacts\""
acc_toml_drop "${node_toml}" template.artifacts
acc_toml_set "${node_toml}" network deny_always_file "\"${config_dir}/deny.always\""
acc_toml_set "${node_toml}" network.ingress listen "\"127.0.0.1:${ingress_port}\""
acc_toml_set "${node_toml}" network.ingress advertise "\"127.0.0.1:${ingress_port}\""
acc_toml_set "${node_toml}" network.ingress forwarded_metadata_key_file "\"${secrets}/ingress-forwarding-key\""
acc_toml_set "${node_toml}" network.native dns_resolver "\"${dns_resolver}\""
mkdir -p "${config_dir}/egress-policies"
acc_native_plane "${node_toml}"
acc_slot_node "${node_toml}" node1
acc_toml_set "${node_toml}" network.probes ipv4_endpoint "\"${probe_v4}\""
acc_toml_set "${node_toml}" network.probes ipv6_endpoint "\"${probe_v6}\""
acc_toml_set "${node_toml}" auth admin_token_file "\"${secrets}/admin-token\""
acc_toml_set "${node_toml}" auth control_token_file "\"${secrets}/control-token\""
acc_ticket_keys "${node_toml}" "${secrets}"
acc_toml_drop "${node_toml}" auth.tenants
printf '\n[[auth.tenants]]\nname = "accept01"\ntoken_file = "%s"\n' "${secrets}/tenant-token" >> "${node_toml}"
# A Linux guest starts only on an overlay root: the input image becomes one.
ACC_TEMPLATE_BACKEND=cloud-hv acc_overlay_template "${node_toml}" acceptance "${mount_dir}/rootfs.ext4" \
  "${mount_dir}" "${bin}" || acc_die "cannot make the acceptance overlay template"
acc_toml_valid "${node_toml}" || acc_die "the node file does not parse"
if ! "${bin}/agentrund" --config "${node_toml}" --check > "${report_dir}/check.log" 2>&1; then
  acc_die "agentrund refuses the configuration: $(tail -n 2 "${report_dir}/check.log" | tr '\n' ' ')"
fi

acc_start_remote node "${report_dir}/remote.log" "${bin}/agentrund" "${node_toml}"
acc_wait_remote "${mount_dir}/run" node-remote 120 \
  || acc_die "the remote process does not serve: $(chv_tail "${report_dir}/remote.log" 3)"
acc_start_net node "${report_dir}/net.log" "${bin}/agentrund" "${node_toml}"
acc_wait_net "${mount_dir}/run" node-net 60 \
  || acc_die "the network process does not listen: $(chv_tail "${report_dir}/net.log" 3)"
acc_start_node node "${report_dir}/node.log" env RUST_LOG="agentrun=info,warn" \
  "${bin}/agentrund" --config "${node_toml}"
acc_wait_port "${node_port}" node 240 \
  || acc_die "the node does not listen on ${node_port}: $(chv_tail "${report_dir}/node.log" 3)"
# Listening is not serving: the first step creates at once.
acc_wait_ready "${node_port}" node 240 \
  || acc_die "the node is not ready: $(chv_tail "${report_dir}/node.log" 3)"
acc_wait_templates "${report_dir}/node.log" \
  || acc_die "the node does not hold its template"

cli() { # <token-file> <arguments...>
  local token="$1"; shift
  "${bin}/agentrun" --endpoint "${endpoint}" --token-file "${token}" "$@"
}
# Every tenant command is one of the CLI's sandbox group.
tenant() { cli "${secrets}/tenant-token" sandbox "$@"; }
# The node's own template routes, as the admin credential.
admin() { # <method> <path> [JSON body]
  curl -sS --fail-with-body -X "$1" -H "Authorization: Bearer $(cat "${secrets}/admin-token")" \
    -H "content-type: application/json" ${3:+--data "$3"} "${endpoint}$2"
}
sandbox_id() { grep -oE "ar1-[0-9a-z]{8}-[0-9a-z]{25}-[0-9a-z]{8}" | head -1; }
succeeds() { # <description> <command...>
  local description="$1"; shift
  if "$@" >> "${report_dir}/cli.log" 2>&1; then acc_pass "${description}"; else acc_fail "${description}"; fi
}
# guest <sandbox> <command...>: one exec's standard output; its errors go to cli.log.
guest() {
  local id="$1"; shift
  tenant exec "${id}" -- "$@" 2>> "${report_dir}/cli.log"
}

# chv_create <label> <create arguments...>: a create; the new id in chv_id, and remembered so the
# kill claim ends it. A refusal is a failed step.
chv_sandboxes=()
chv_id=""
chv_create() {
  local label="$1" answer
  shift
  answer="$(tenant create "$@" 2>&1)"
  printf '== create %s\n%s\n' "${label}" "${answer}" >> "${report_dir}/cli.log"
  chv_id="$(sandbox_id <<< "${answer}")"
  if [[ -z "${chv_id}" ]]; then
    acc_fail "${label}: the create was refused: $(tail -n 2 <<< "${answer}" | tr '\n' ' ')"
    return 1
  fi
  chv_sandboxes+=("${chv_id}")
  acc_pass "${label}: created ${chv_id}"
}

# owner_file <sandbox>: the owner manifest the driver published for the sandbox's VMM.
owner_file() {
  local file
  for file in "${vms_dir}"/*/owner.json; do
    [[ -f "${file}" ]] || continue
    if [[ "$(acc_json "${file}" owner_lease sandbox_id 2>/dev/null)" == "$1" ]]; then
      printf '%s\n' "${file}"
      return 0
    fi
  done
  return 1
}

# The first of ro and rw in a mount's options.
chv_access() {
  local option
  for option in ${1//,/ }; do
    case "${option}" in ro | rw) printf '%s\n' "${option}"; return 0 ;; esac
  done
}

# chv_has_option <options> <option>: prints the option when the list holds it.
chv_has_option() {
  [[ ",$1," == *",$2,"* ]] && printf '%s\n' "$2"
}

# await_leaf <file> <expected>: a leaf's CPU share is written by the pool's thread, off the
# create's path, so it is polled for 10 s (40 x 0.25 s); what was read last is in chv_leaf_value.
chv_leaf_value=""
await_leaf() {
  local i
  for (( i = 0; i < 40; i++ )); do
    chv_leaf_value="$(cat "$1" 2>/dev/null)"
    [[ "${chv_leaf_value}" == "$2" ]] && return 0
    sleep 0.25
  done
  return 1
}

# expect_guest <label> <sandbox>: what every boot, restore, resume and boot over a disk must show.
expect_guest() {
  local label="$1" id="$2" version mounts tools_opts root root_opts echoed
  version="$(guest "${id}" cat /proc/version)"
  if [[ "${version}" == Linux* ]]; then
    acc_pass "${label}: an exec answers (${version%% (*})"
  else
    acc_fail "${label}: an exec does not answer: /proc/version reads '${version}'"
  fi
  acc_expect "${label}: PID 1 comes from the shared tools drive" /run/agentrun-tools/bin/agentrun-agent \
    "$(guest "${id}" readlink /proc/1/exe)"
  mounts="$(guest "${id}" cat /proc/mounts)"
  tools_opts="$(awk '$2 == "/run/agentrun-tools" { o = $4 } END { print o }' <<< "${mounts}")"
  acc_expect "${label}: the tools mount is read-only" ro "$(chv_access "${tools_opts}")"
  root="$(awk '$2 == "/" { r = $1 " " $3 } END { print r }' <<< "${mounts}")"
  acc_expect "${label}: the guest's root is an overlay" "overlay overlay" "${root}"
  echoed="$(guest "${id}" sh -c "echo ${id} > /root/acceptance && cat /root/acceptance")"
  acc_expect "${label}: a file written in the guest reads back" "${id}" "${echoed}"
  # The node's default, which the agent mounts again from the kernel's own.
  root_opts="$(awk '$2 == "/" { o = $4 } END { print o }' <<< "${mounts}")"
  acc_expect "${label}: the root is mounted noatime" noatime "$(chv_has_option "${root_opts}" noatime)"
}

# expect_served <label> <sandbox> <owner manifest> <vmm pid>: a local writer over a read-only
# device, whatever serves its base. A root the node laid over a file, with no root backing opened on
# the scratch, has no device to judge: the three steps of the device are unported, and the writer,
# the block size and a writable block descriptor are judged all the same.
expect_served() {
  local label="$1" id="$2" owner="$3" pid="$4" kind device writer fd target flags ro=0 on_file=0
  local -a written=()
  kind="$(acc_json "${owner}" spec root backing kind)"
  if [[ "${kind}" == local_chain ]] \
    && [[ -z "$(find "${mount_dir}" -path '*/root-backings/*' -name worker.spec.json -print -quit 2>/dev/null)" ]]; then
    on_file=1
    acc_unported "${label}: the root is a local writer over a device" "${no_served_root}"
    acc_unported "${label}: the root names its device" "${no_served_root}"
  else
    acc_expect "${label}: the root is a local writer over a device" device_under_writer "${kind}"
    device="$(acc_json "${owner}" spec root backing device 2>/dev/null)"
    if [[ -n "${device}" && "${device}" != None ]]; then
      acc_pass "${label}: the root names its device (${device})"
    else
      acc_fail "${label}: the owner manifest names no device under the root"
    fi
  fi
  writer="$(acc_json "${owner}" spec root backing writer 2>/dev/null)"
  if [[ -n "${writer}" && -f "$(readlink -f "${writer}")" ]]; then
    acc_pass "${label}: the guest writes a local delta, a regular file (${writer})"
  else
    acc_fail "${label}: the writer ${writer:-(none)} is not a regular file"
  fi
  for fd in /proc/"${pid}"/fd/*; do
    target="$(readlink -f "${fd}" 2>/dev/null)" || continue
    [[ -b "${target}" ]] || continue
    flags="$(awk '/^flags:/ { print $2 }' "/proc/${pid}/fdinfo/${fd##*/}" 2>/dev/null)"
    if [[ "${flags}" =~ ^[0-7]+$ ]] && (( (8#${flags} & 3) == 0 )); then
      ro=$(( ro + 1 ))
    else
      written+=("${fd##*/}:${target}:${flags:-unread}")
    fi
  done
  if (( ro > 0 && ${#written[@]} == 0 )); then
    acc_pass "${label}: every block descriptor the VMM holds is O_RDONLY (${ro})"
  elif (( on_file && ro == 0 && ${#written[@]} == 0 )); then
    acc_unported "${label}: every block descriptor the VMM holds is O_RDONLY" "${no_served_root}"
  else
    acc_fail "${label}: block descriptors the VMM holds: ${ro} read-only, others: ${written[*]:-none}"
  fi
  acc_expect "${label}: the guest's root disk has 4096-byte logical blocks" 4096 \
    "$(guest "${id}" cat /sys/block/vdb/queue/logical_block_size)"
}

# expect_tools_shared <label> <vmm pid>: the VMM holds the node's one read-only copy of the tools
# drive open, and not the file the operator configured.
expect_tools_shared() {
  local label="$1" pid="$2" digest pooled configured fd inode held=none
  digest="$(sha256sum "$(readlink -f "${tools}")" | cut -d' ' -f1)"
  pooled="$(stat -L -c '%d:%i' "${data_dir}/tools/${digest}.img" 2>/dev/null)"
  configured="$(stat -L -c '%d:%i' "${tools}" 2>/dev/null)"
  for fd in /proc/"${pid}"/fd/*; do
    inode="$(stat -L -c '%d:%i' "${fd}" 2>/dev/null)" || continue
    case "${inode}" in
      "${pooled}") held=store ;;
      "${configured}") held=configured; break ;;
    esac
  done
  acc_expect "${label}: the tools drive shares its immutable store inode" "store 444" \
    "${held} $(stat -L -c '%a' "${data_dir}/tools/${digest}.img" 2>/dev/null)"
}

# expect_vmm <label> <sandbox> <class>: the VMM as the owner manifest the driver published names it.
expect_vmm() {
  local label="$1" id="$2" class="$3" owner pid vcpus backend_id uid cgroup leaf memory_max oom
  if ! owner="$(owner_file "${id}")"; then
    acc_fail "${label}: no owner manifest under ${vms_dir} names ${id}"
    return 1
  fi
  pid="$(acc_json "${owner}" pid)"
  vcpus="$(acc_json "${owner}" spec size vcpus)"
  backend_id="$(acc_json "${owner}" backend_id)"
  if ! [[ "${pid}" =~ ^[0-9]+$ ]] || [[ ! -r "/proc/${pid}/status" ]]; then
    acc_fail "${label}: the VMM ${pid:-(none)} the owner manifest names does not run"
    return 1
  fi
  uid=$(( account_base + pid ))
  acc_expect "${label}: the VMM runs as the account of its process id" "${uid} ${uid} ${uid} ${uid}" \
    "$(awk '/^Uid:/ { print $2, $3, $4, $5 }' "/proc/${pid}/status")"
  expect_tools_shared "${label}" "${pid}"
  acc_expect "${label}: the VMM holds no capability" 0000000000000000 \
    "$(awk '/^CapEff:/ { print $2 }' "/proc/${pid}/status")"
  acc_expect "${label}: the VMM gains no privilege" 1 "$(awk '/^NoNewPrivs:/ { print $2 }' "/proc/${pid}/status")"
  if [[ "$(readlink "/proc/${pid}/ns/net")" != "$(readlink /proc/1/ns/net)" ]]; then
    acc_pass "${label}: the VMM runs outside the host's network namespace"
  else
    acc_fail "${label}: the VMM runs in the host's network namespace"
  fi
  cgroup="$(sed -n 's/^0:://p' "/proc/${pid}/cgroup")"
  acc_expect "${label}: the VMM's leaf is named by its backend id" "${backend_id}" "$(basename "${cgroup}")"
  leaf="/sys/fs/cgroup${cgroup}"
  memory_max="$(cat "${leaf}/memory.max" 2>/dev/null)"
  if [[ "${memory_max}" =~ ^[0-9]+$ ]] && (( memory_max > 512 * 1024 * 1024 )); then
    acc_pass "${label}: the VMM's leaf is held to a memory limit (${memory_max})"
  else
    acc_fail "${label}: the VMM's leaf memory.max is '${memory_max}', not a limit above 512 MiB"
  fi
  oom="${ls_oom}"
  [[ "${class}" != best-effort ]] || oom="${be_oom}"
  acc_expect "${label}: the VMM's OOM score" "${oom}" "$(cat "/proc/${pid}/oom_score_adj" 2>/dev/null)"
  if [[ "${class}" == best-effort ]]; then
    await_leaf "${leaf}/cpu.idle" 1
    acc_expect "${label}: the VMM runs on idle CPU only" 1 "${chv_leaf_value}"
  else
    await_leaf "${leaf}/cpu.weight" "$(( 100 * vcpus ))"
    acc_expect "${label}: the VMM is weighted by its ${vcpus} vCPUs" "$(( 100 * vcpus ))" "${chv_leaf_value}"
  fi
  if (( served_root )); then
    expect_served "${label}" "${id}" "${owner}" "${pid}"
  fi
}

# chv_disk_rate <label> <sandbox>: a write of what the class's ceiling lets through in
# ${be_write_secs} s, past two buckets of burst (one that is full, and one that an idle time fills
# meanwhile), takes at least 90% of that time. It ends with sync(2), not an fsync of the file: the
# guest's root overlay is mounted volatile and skips fsync, which would time the page cache.
chv_disk_rate() {
  local label="$1" id="$2" owner vcpus rate probe floor started took
  owner="$(owner_file "${id}")" && vcpus="$(acc_json "${owner}" spec size vcpus)"
  if ! [[ "${vcpus:-}" =~ ^[0-9]+$ ]]; then
    acc_fail "${label}: no owner manifest gives the vCPUs of ${id}"
    return
  fi
  rate=$(( be_disk_mib_per_sec * vcpus ))
  probe=$(( rate * (2 * be_burst_secs + be_write_secs) ))
  floor=$(( be_write_secs * 1000 ))
  started="$(acc_now_ms)"
  if ! guest "${id}" sh -c "dd if=/dev/zero of=/root/rate-probe bs=1M count=${probe} 2>/dev/null && sync" > /dev/null; then
    acc_fail "${label}: the ${probe} MiB write did not complete"
    return
  fi
  took=$(( $(acc_now_ms) - started ))
  guest "${id}" rm -f /root/rate-probe > /dev/null
  printf '%s\t%s\t%s\t%s\n' "${label}" "${probe}" "${took}" "${rate}" >> "${report_dir}/disk-rate.tsv"
  if (( took * 10 >= floor * 9 )); then
    acc_pass "${label}: its disk is held to its class's ceiling: ${probe} MiB took ${took} ms at ${rate} MiB/s"
  else
    acc_fail "${label}: its disk is not held to its class's ceiling: ${probe} MiB took ${took} ms, under 90% of the ${floor} ms floor of ${rate} MiB/s"
  fi
}

# chv_vmms_on_mount: the Cloud Hypervisor processes that hold the scratch mount.
chv_vmms_on_mount() {
  local pid
  local -a found=()
  for pid in $(fuser -m "${mount_dir}" 2>/dev/null); do
    pid="${pid//[^0-9]/}"
    [[ -n "${pid}" ]] || continue
    [[ "$(readlink -f "/proc/${pid}/exe" 2>/dev/null)" == "${cloud_hv}" ]] && found+=("${pid}")
  done
  printf '%s\n' "${found[*]}"
}

# 1. The template's startup snapshot: a boot, then a snapshot the VMM makes in the directory the
#    node lends it.
if admin POST /v1/templates/acceptance/startup '{"vcpus": 2, "mem_mib": 512}' \
  > "${report_dir}/startup.json" 2>> "${report_dir}/cli.log"; then
  acc_expect "the template's startup snapshot is prepared: a boot, then a snapshot in the directory the node lends the VMM" \
    acceptance "$(acc_json "${report_dir}/startup.json" template 2>/dev/null)"
else
  acc_fail "the template's startup snapshot was not prepared: $(head -c 300 "${report_dir}/startup.json")"
fi


# 2-4. A boot and a restore of each class.
ls_boot="" ls_restore=""
for class in latency-sensitive best-effort; do
  if chv_create "${class} boot" --template acceptance --warm never --vcpus 1 --mem-mib 512 --class "${class}"; then
    [[ "${class}" == best-effort ]] || ls_boot="${chv_id}"
    expect_guest "${class} boot" "${chv_id}"
    expect_vmm "${class} boot" "${chv_id}" "${class}"
    [[ "${class}" != best-effort ]] || chv_disk_rate "best-effort boot" "${chv_id}"
  fi
  if chv_create "${class} restore" --template acceptance --startup --class "${class}"; then
    [[ "${class}" == best-effort ]] || ls_restore="${chv_id}"
    expect_guest "${class} restore" "${chv_id}"
    expect_vmm "${class} restore" "${chv_id}" "${class}"
    [[ "${class}" != best-effort ]] || chv_disk_rate "best-effort restore" "${chv_id}"
  fi
done

# 5. A paused sandbox resumes with what its guest wrote before the pause.
if [[ -n "${ls_boot}" ]]; then
  succeeds "a file written before the pause is synced" guest "${ls_boot}" sh -c "echo kept-${ls_boot} > /root/before-pause && sync"
  succeeds "a running sandbox pauses" tenant pause "${ls_boot}"
  succeeds "the paused sandbox resumes" tenant resume "${ls_boot}"
  expect_guest "resume" "${ls_boot}"
  expect_vmm "resume" "${ls_boot}" latency-sensitive
  acc_expect "a paused sandbox resumes with what its guest wrote before the pause" "kept-${ls_boot}" \
    "$(guest "${ls_boot}" cat /root/before-pause)"
else
  acc_fail "the pause and resume did not run: no latency-sensitive boot"
fi

# The root's overlay is volatile, so the pause's freeze writes back what no sync did, and the boot
# over the disk must clear the marker the mount left on it.
if [[ -n "${ls_restore}" ]]; then
  root_opts="$(guest "${ls_restore}" cat /proc/mounts | awk '$2 == "/" { o = $4 } END { print o }')"
  # A kernel that names the overlay's sync mode spells the option fsync=volatile.
  root_volatile="$(chv_has_option "${root_opts}" volatile \
    || chv_has_option "${root_opts}" fsync=volatile)"
  acc_expect "the root's overlay is volatile" volatile "${root_volatile#fsync=}"
  succeeds "a marker is written with no sync" guest "${ls_restore}" sh -c "echo unsynced-${ls_restore} > /root/unsynced-marker"
  succeeds "a sandbox pauses to its disk alone" tenant pause "${ls_restore}" --kind filesystem-only
  succeeds "a sandbox paused to its disk resumes by a boot" tenant resume "${ls_restore}"
  expect_guest "boot over disk" "${ls_restore}"
  expect_vmm "boot over disk" "${ls_restore}" latency-sensitive
  acc_expect "the boot over the disk keeps what the pause's freeze wrote back" "unsynced-${ls_restore}" \
    "$(guest "${ls_restore}" cat /root/unsynced-marker)"
else
  acc_fail "the pause to the disk did not run: no latency-sensitive restore"
fi

# 6. A killed sandbox leaves no VMM and no run directory.
for id in ${chv_sandboxes[@]+"${chv_sandboxes[@]}"}; do
  succeeds "sandbox ${id} is deleted" tenant delete "${id}"
done
vmms="" entries=""
for (( i = 0; i < 40; i++ )); do
  vmms="$(chv_vmms_on_mount)"
  entries="$(ls -A "${vms_dir}" 2>/dev/null | tr '\n' ' ')"
  [[ -z "${vmms}" && -z "${entries// /}" ]] && break
  sleep 0.25
done
acc_expect "a killed sandbox leaves no Cloud Hypervisor holding the scratch" none "${vmms:-none}"
entries="${entries% }"
acc_expect "a killed sandbox leaves no run directory under ${vms_dir}" empty "${entries:-empty}"

acc_hub_settled "after the kills" admin GET "/v1/network?slots=true&limit=500"

# The external vhost-user-fs steps, with the drill's own provider.
if [[ -n "${virtiofsd}" ]]; then
  fs_drill
fi

# The user's image is unchanged after the lifecycle.
acc_expect "the user image is unchanged after the lifecycle" "${image_sha256}" \
  "$(sha256sum "${mount_dir}/rootfs.ext4" | cut -d' ' -f1)"
