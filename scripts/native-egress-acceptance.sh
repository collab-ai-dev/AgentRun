#!/usr/bin/env bash
# What a real guest on a native node can and cannot reach.
#
# On a standalone node on a filesystem of its own the drill proves that:
# - a guest resolves a name through its node's resolver and reaches the address it resolved; it
#   is refused the host's own addresses where a service really listens (each is checked to
#   answer from the host first, so a refusal is the policy's and not an absent listener's) and
#   the metadata address. The listener in the guest's own jail may accept the connection and
#   judge it afterwards; "refused" means no byte of the destination answers;
# - the node's policy table binds the guest while it runs and holds one binding for each live
#   guest;
# - the same holds after a pause and resume (which give the guest a new interface) and after the
#   control process restarts and recovers a guest that outlived it;
# - it holds too after the control process is killed and records nothing of the slots it held: each
#   guest keeps its TAP, and the TAPs of the stock that died with the process leave the hub;
# - a second guest is bound beside the first; killing either leaves the other's binding and
#   reach, and a killed guest leaves no binding;
# - a guest of warm stock is isolated and bound to its create's policy, admitted to nothing and
#   not listed, until a take; the take binds and admits it; a second take of the same stock finds
#   none, and a repeated take under one operation answers the sandbox it took;
# - every flow is audited: the lookup of the allowed name, the request there and each refused
#   connection are records of its sandbox in the network process's audit file, which only that
#   process's account reads;
# - a start under a changed deny file moves no running guest: it keeps its binding revision and
#   the reach its egress worker gives it, the kernel's rules hold the new file for it at once,
#   and a guest created once a worker of the new file takes executions is refused what the file
#   names; a later start under the old file gives the running guest its whole reach back.
#
# A failed step is recorded and the run goes on (there is deliberately no `set -e`); only a
# missing precondition stops it. The last line of summary.txt is the verdict; the exit status is
# 1 when any step failed.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 1
# The library sources scripts/acceptance-env.sh, the variables and defaults every drill derives
# from, beside itself.
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh || exit 1

usage() {
  cat >&2 <<'EOF'
usage: scripts/native-egress-acceptance.sh --image FILE --mount DIR
    --firecracker BINARY --kernel VMLINUX --tools IMAGE --rootfs IMAGE
    [--cloud-hv BINARY --cloud-hv-kernel BZIMAGE]
    --probe-v4 HOST:PORT --probe-v6 [ADDR]:PORT --dns-resolver ADDR:PORT
    [--allowed-name NAME] [--builtin-deny-only]
    [--size SIZE] [--port-base PORT] [--report-dir DIR] [--no-build]
    [--worker-probes] [--worker-resources] [--collision-only] [--load-only]
    [--kvm-acceptance] [--transport-probes]

  --image FILE            scratch filesystem image to create; must not exist
  --mount DIR             where it is mounted; absent or empty, at most 46 bytes
  --firecracker BINARY    the prepared current-source Firecracker ($AGENTRUN_FIRECRACKER)
  --kernel VMLINUX        the prepared guest kernel ($AGENTRUN_KERNEL)
  --tools IMAGE           tools drive, with IMAGE.manifest beside it ($AGENTRUN_TOOLS)
  --rootfs IMAGE          template image: plain ext4, no agent, holding python3 ($AGENTRUN_ROOTFS)
  --cloud-hv BINARY       run the node on Cloud Hypervisor (needs --cloud-hv-kernel);
  --cloud-hv-kernel BZIMAGE  --firecracker and --kernel are still required and verified
  --probe-v4 HOST:PORT    reachable TCP endpoint for the node's IPv4 probe ($AGENTRUN_PROBE_V4)
  --probe-v6 [ADDR]:PORT  reachable TCP endpoint for the node's IPv6 probe ($AGENTRUN_PROBE_V6)
  --dns-resolver ADDR:PORT  a resolver reachable over UDP and TCP ($AGENTRUN_DNS_RESOLVER)
  --allowed-name NAME     a public name the guest must resolve and reach on port 80
                          (default example.com)
  --builtin-deny-only     deploy a deny file that names nothing
  --size SIZE             scratch filesystem size (default 16G)
  --port-base PORT        first of four loopback ports (default 2705 + 1000 x slot):
                          node API, ingress, unused, the host's UDP witness
  --report-dir DIR        report directory (default /tmp/native-egress-acceptance.XXXXXX)
  --no-build              use the release binaries as they are
  --worker-probes         egress worker crash recovery, version replacement and retirement
  --worker-resources      also sample 50 real idle guests (32 GiB of available memory)
  --collision-only        only the 50-guest resource and collision population, then exit
  --load-only             only the 50-guest load matrix (AGENTRUN_EGRESS_LOAD_BIN)
  --kvm-acceptance        afterwards, run scripts/linux-kvm-acceptance.sh on this run's node
  --transport-probes      SSH git clone, a MySQL/TLS fixture and QUIC in the guest
EOF
  exit 2
}

image=""
mount_dir=""
firecracker="${AGENTRUN_FIRECRACKER:-}"
kernel="${AGENTRUN_KERNEL:-}"
tools="${AGENTRUN_TOOLS:-}"
rootfs="${AGENTRUN_ROOTFS:-}"
cloud_hv=""
cloud_hv_kernel=""
probe_v4="${AGENTRUN_PROBE_V4:-}"
probe_v6="${AGENTRUN_PROBE_V6:-}"
dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
allowed_name="example.com"
builtin_deny_only=0
size="16G"
port_base=""
report_dir=""
build=1
worker_probes=0
worker_resources=0
collision_only=0
load_only=0
kvm_acceptance=0
transport_probes=0
transport_unported=0

while (( $# > 0 )); do
  case "$1" in
    --image | --mount | --firecracker | --kernel | --tools | --rootfs | --cloud-hv \
      | --cloud-hv-kernel | --probe-v4 | --probe-v6 | --dns-resolver | --allowed-name | --size \
      | --port-base | --report-dir)
      (( $# >= 2 )) || usage
      case "$1" in
        --image) image="$2" ;;
        --mount) mount_dir="$2" ;;
        --firecracker) firecracker="$2" ;;
        --kernel) kernel="$2" ;;
        --tools) tools="$2" ;;
        --rootfs) rootfs="$2" ;;
        --cloud-hv) cloud_hv="$2" ;;
        --cloud-hv-kernel) cloud_hv_kernel="$2" ;;
        --probe-v4) probe_v4="$2" ;;
        --probe-v6) probe_v6="$2" ;;
        --dns-resolver) dns_resolver="$2" ;;
        --allowed-name) allowed_name="$2" ;;
        --size) size="$2" ;;
        --port-base) port_base="$2" ;;
        --report-dir) report_dir="$2" ;;
      esac
      shift 2
      ;;
    --builtin-deny-only) builtin_deny_only=1; shift ;;
    --no-build) build=0; shift ;;
    --worker-probes) worker_probes=1; shift ;;
    --worker-resources) worker_probes=1; worker_resources=1; shift ;;
    --collision-only) worker_probes=1; worker_resources=1; collision_only=1; shift ;;
    --load-only) worker_probes=1; worker_resources=1; collision_only=1; load_only=1; shift ;;
    --kvm-acceptance) kvm_acceptance=1; shift ;;
    --transport-probes) transport_probes=1; shift ;;
    *) usage ;;
  esac
done

# The network process runs under the deployed unit file; 0 runs it bare on a host without
# systemd and skips the hot-upgrade steps.
export ACC_NET_UNIT="${ACC_NET_UNIT:-1}"

acc_slot_claim 1
port_base="${port_base:-$(acc_slot_port 2705)}"

[[ -n "${image}" && -n "${mount_dir}" && -n "${firecracker}" && -n "${kernel}" && -n "${tools}" \
  && -n "${rootfs}" && -n "${probe_v4}" && -n "${probe_v6}" && -n "${dns_resolver}" \
  && -n "${allowed_name}" && -n "${size}" ]] || usage
if [[ -n "${cloud_hv}" && -z "${cloud_hv_kernel}" ]] || [[ -z "${cloud_hv}" && -n "${cloud_hv_kernel}" ]]; then
  usage
fi
[[ "${port_base}" =~ ^[0-9]+$ ]] && (( 10#${port_base} > 0 && 10#${port_base} + 3 < 65536 )) || usage
port_base=$(( 10#${port_base} ))
if (( load_only )); then
  if [[ -z "${AGENTRUN_EGRESS_LOAD_BIN:-}" || ! -x "${AGENTRUN_EGRESS_LOAD_BIN}" ]]; then
    echo "--load-only requires an executable AGENTRUN_EGRESS_LOAD_BIN" >&2
    exit 2
  fi
fi
if [[ -n "${AGENTRUN_EGRESS_LOAD_MEMORY_MIB:-}" ]]; then
  if ! (( load_only )) || ! [[ "${AGENTRUN_EGRESS_LOAD_MEMORY_MIB}" =~ ^[0-9]+$ ]] \
    || (( 10#${AGENTRUN_EGRESS_LOAD_MEMORY_MIB} < 256 || 10#${AGENTRUN_EGRESS_LOAD_MEMORY_MIB} > 2048 )); then
    echo "AGENTRUN_EGRESS_LOAD_MEMORY_MIB requires --load-only and a cap from 256 through 2048 MiB" >&2
    exit 2
  fi
fi
acc_args_checked

report_dir="${report_dir:-$(mktemp -d /tmp/native-egress-acceptance.XXXXXX)}"
acc_report_init "${report_dir}"
acc_require_socket_fit "${mount_dir}"

node_port="${port_base}"
ingress_port=$(( port_base + 1 ))
spare_port=$(( port_base + 2 ))
udp_port=$(( port_base + 3 ))
endpoint="http://127.0.0.1:${node_port}"
bin="${AGENTRUN_ACCEPTANCE_BIN:-$(realpath -m "${CARGO_TARGET_DIR:-${PWD}/target}")/release}"
tenant_name="accept01"
secrets="${mount_dir}/secrets"
config="${mount_dir}/config"
node_config="${config}/node.toml"
audit_file="${mount_dir}/run/net/egress-audit.jsonl"
worker_binary="${config}/worker"
witness_ns="negw${ACC_SLOT}"
witness_link="negw${ACC_SLOT}h"
witness_v4="198.51.100.$(( 4 * ACC_SLOT + 2 ))"
witness_v6="2001:db8:5e:${ACC_SLOT}::2"
witness_port=7
witness_checks=8
witness_owned=0
witness_server=""
udp_witness=""
node_instance_uid=""
hub=""
table=""
marks_table=""
isolated_ns=""
link_prefix=""
retired_worker_id=""
retired_worker_unit=""

# --- requirements --------------------------------------------------------------------------------

required_host=(curl openssl python3 fuser ss mount nft ip nsenter)
(( worker_resources )) && required_host+=(conntrack tcpdump)
acc_require_host "${required_host[@]}"
acc_require_agentrun_runtime "${firecracker}" "${kernel}"
firecracker="${ACC_FIRECRACKER}"
kernel="${ACC_KERNEL}"
acc_require_file "--tools" "${tools}"
acc_require_file "--rootfs" "${rootfs}"
if [[ -n "${cloud_hv}" ]]; then
  acc_require_file "--cloud-hv" "${cloud_hv}"
  acc_require_file "--cloud-hv-kernel" "${cloud_hv_kernel}"
  cloud_hv="$(readlink -f "${cloud_hv}")"
  cloud_hv_kernel="$(readlink -f "${cloud_hv_kernel}")"
  export ACC_TEMPLATE_BACKEND=cloud-hv
fi

for port in "${node_port}" "${ingress_port}" "${spare_port}" "${udp_port}"; do
  acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
done
for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}" "${allowed_name}:80"; do
  acc_reachable "${target}" || acc_die "${target} is not reachable from the host"
done

# The destinations a guest must be refused: the host's own addresses where a service answers on
# port 22, and the metadata address. Addresses another run made are left out because they go
# when that run ends: a hub's uplink (av...), a Docker network (br-...), and the three
# documentation ranges, which witness networks use.
denied=()
udp_targets=()
icmp_targets=()
while read -r address; do
  [[ -n "${address}" ]] || continue
  if acc_reachable "${address}:22"; then
    denied+=("${address}:22")
    udp_targets+=("udp:${address}:${udp_port}")
    icmp_targets+=("icmp:${address}")
  fi
done < <(ip -4 -o addr show scope global \
  | awk '$2 !~ /^(av|br-)/ && $4 !~ /^(192\.0\.2|198\.51\.100|203\.0\.113)\./ { split($4, a, "/"); print a[1] }')
(( ${#denied[@]} > 0 )) || acc_die "no address of this host answers on port 22, so there is no live service to be refused"
denied+=("169.254.169.254:80")
acc_note "refused destinations: ${denied[*]}"

acc_alone "at start"

if (( build )); then
  cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-cli \
    > "${report_dir}/build.log" 2>&1 \
    || acc_die "release build failed: $(tail -3 "${report_dir}/build.log" | tr '\n' ' ')"
  if (( worker_probes )); then
    if grep -qxF 'name = "agentrun-bench-egress-inspect"' crates/tools/bench/Cargo.toml; then
      cargo build --release -p agentrun-bench --bin agentrun-bench-egress-inspect \
        >> "${report_dir}/build.log" 2>&1 \
        || acc_die "release build failed: $(tail -3 "${report_dir}/build.log" | tr '\n' ' ')"
    else
      acc_unported "the worker inventory probe build" "agentrun-bench has no agentrun-bench-egress-inspect, which reads an egress worker's admissions from its management socket"
    fi
  fi
fi

# --- teardown ------------------------------------------------------------------------------------

teardown() {
  acc_stop collision-capture
  acc_stop collision-trace
  if (( transport_probes )); then acc_stop_checked protocol-targets; fi
  acc_stop_checked node
  acc_kill_on_scratch "${firecracker}" ${cloud_hv:+"${cloud_hv}"}
  acc_close_backings "${mount_dir}/run"
  acc_stop_checked node-remote
  acc_stop_checked node-net
  [[ -d "${mount_dir}/config" ]] && cp -r "${mount_dir}/config" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${firecracker}" ${cloud_hv:+"${cloud_hv}"}
  acc_cgroup_tree_destroy "${report_dir}/node.log"
  acc_native_net_destroy "${report_dir}/node.log" "${node_config}"
  acc_result "native egress acceptance" "${report_dir}"
  exit $?
}

acc_scratch_create "${image}" "${mount_dir}" "${size}" \
  || acc_die "the scratch filesystem ${image} could not be made at ${mount_dir}"
trap teardown EXIT
export ACC_RUN_DIR="${ACC_RUN_DIR:-${mount_dir}/run}"

mkdir -p "${mount_dir}/node" "${mount_dir}/artifacts" "${secrets}" "${config}"
chmod 0700 "${secrets}"

env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR="${mount_dir}/node" AGENTRUN_ARTIFACT_ROOT="${mount_dir}/artifacts" \
  scripts/doctor.sh > "${report_dir}/doctor.log" 2>&1 \
  || acc_die "scripts/doctor.sh failed: $(grep FAIL "${report_dir}/doctor.log" | tr '\n' ' ')"
# What this host forwards for a guest is its ICMP (the workers carry its TCP and UDP from sockets
# of their own), and a forwarded packet passes every forward chain of the host, another table's
# among them. One that drops by policy stops it, so an echo step of that chain's family times out
# on such a host whatever the node does: said in the summary, where the step is read.
foreign_forward="$(sed -n 's/^WARN foreign-forward: //p' "${report_dir}/doctor.log" | head -1)"
[[ -n "${foreign_forward}" ]] \
  && acc_note "WARN this host does not carry a guest's forwarded packets of the family named: ${foreign_forward}"

cp --reflink=auto "${rootfs}" "${mount_dir}/rootfs.ext4" && chmod 0444 "${mount_dir}/rootfs.ext4" \
  || acc_die "the template image could not be copied onto the scratch filesystem"
acc_stage_tools "${tools}" "${mount_dir}" || acc_die "the tools drive ${tools} could not be staged"
tools="${ACC_TOOLS}"
for name in admin-token control-token tenant-token ingress-forwarding-key; do
  acc_secret "${secrets}/${name}" || acc_die "the secret ${secrets}/${name} could not be made"
done

# The deny file. With --builtin-deny-only only the loopback, link-local and unspecified ranges the
# node always denies stand between a guest and the host; otherwise the shipped file without the
# two documentation ranges the witness network is addressed from.
if (( builtin_deny_only )); then
  echo "# the ranges the node always denies are the only ones here" > "${config}/deny.always"
else
  grep -vxF -e 198.51.100.0/24 -e 2001:db8::/32 deploy/deny.always.example > "${config}/deny.always"
fi
# No internal destination is opened to a guest of this node.
echo "# no internal destination is opened to a guest of this node" > "${config}/internal-allow"

# --- the node file -------------------------------------------------------------------------------

cp deploy/agentrund.example.toml "${node_config}"
acc_node_dirs "${node_config}" "${mount_dir}/node"
acc_toml_set "${node_config}" node run_dir "\"${mount_dir}/run\""
acc_toml_set "${node_config}" api listen "\"127.0.0.1:${node_port}\""
# A loopback node of its own: cleartext on loopback, no identity of a deployment.
acc_toml_set "${node_config}" api advertise "\"127.0.0.1:${node_port}\""
acc_toml_set "${node_config}" api transport '"loopback-cleartext"'
acc_toml_drop "${node_config}" tls
acc_toml_set "${node_config}" vmm.firecracker binary "\"$(readlink -f "${firecracker}")\""
acc_toml_set "${node_config}" vmm.firecracker kernel "\"$(readlink -f "${kernel}")\""
acc_toml_set "${node_config}" vmm tools_drive "\"$(readlink -f "${tools}")\""
acc_toml_set "${node_config}" artifact_storage root "\"${mount_dir}/artifacts\""
acc_toml_drop "${node_config}" template.artifacts
acc_toml_set "${node_config}" network deny_always_file "\"${config}/deny.always\""
acc_toml_set "${node_config}" network internal_allow_file "\"${config}/internal-allow\""
# The example names a production host's disk volumes: this node measures its scratch alone.
acc_toml_drop "${node_config}" capacity.disk.volumes
acc_toml_set "${node_config}" capacity.disk node_reserve_mib 0
# Nor the production host's hydration and chunk directories: none on the scratch.
acc_toml_set "${node_config}" hydration dirs '[]'
acc_toml_set "${node_config}" remote_block sparse_cache_dir "\"${mount_dir}/node/sparse-chunks\""
acc_toml_set "${node_config}" network.ingress listen "\"127.0.0.1:${ingress_port}\""
acc_toml_set "${node_config}" network.ingress advertise "\"127.0.0.1:${ingress_port}\""
acc_toml_set "${node_config}" network.ingress transport '"loopback-cleartext"'
acc_toml_drop "${node_config}" network.ingress.tls
acc_toml_set "${node_config}" network.ingress forwarded_metadata_key_file "\"${secrets}/ingress-forwarding-key\""
acc_toml_set "${node_config}" network.native dns_resolver "\"${dns_resolver}\""

if (( worker_probes )); then
  if [[ ! -x "${bin}/agentrun-bench-egress-inspect" ]]; then
    acc_unported "the egress worker probes" "agentrun-bench builds no agentrun-bench-egress-inspect, which reads an egress worker's admissions from its management socket"
  fi
  # shellcheck source=scripts/egress-worker-lifecycle.sh
  source scripts/egress-worker-lifecycle.sh || acc_die "scripts/egress-worker-lifecycle.sh could not be read"
fi

acc_native_plane "${node_config}"
# The slot's node id, after checking the host holds no other node's tables of that name.
acc_slot_node "${node_config}" node1
# A unit-run network process runs under the plane's own account.
acc_net_unit_prepare "${node_config}"
acc_toml_set "${node_config}" network.probes ipv4_endpoint "\"${probe_v4}\""
acc_toml_set "${node_config}" network.probes ipv6_endpoint "\"${probe_v6}\""
acc_toml_set "${node_config}" auth admin_token_file "\"${secrets}/admin-token\""
acc_toml_set "${node_config}" auth control_token_file "\"${secrets}/control-token\""
acc_ticket_keys "${node_config}" "${secrets}"
acc_toml_drop "${node_config}" auth.tenants
cat >> "${node_config}" <<EOF

[[auth.tenants]]
name = "${tenant_name}"
token_file = "${secrets}/tenant-token"
EOF
acc_overlay_template "${node_config}" acceptance "${mount_dir}/rootfs.ext4" "${mount_dir}" "${bin}" \
  || acc_die "the template image could not be made an overlay root"

# A node-control create and take name the exact incarnation they address.
node_instance_uid="$(acc_uuid_v7)"
acc_toml_set "${node_config}" node instance_uid "\"${node_instance_uid}\""
if [[ -n "${cloud_hv}" ]]; then
  # The shipped file names the Cloud Hypervisor table only in a comment.
  grep -qxF '[vmm.cloud_hv]' "${node_config}" || printf '\n[vmm.cloud_hv]\n' >> "${node_config}"
  acc_toml_set "${node_config}" vmm backend '"cloud-hv"'
  acc_toml_set "${node_config}" snapshot mode '"anon"'
  acc_toml_set "${node_config}" vmm.cloud_hv binary "\"$(readlink -f "${cloud_hv}")\""
  acc_toml_set "${node_config}" vmm.cloud_hv kernel "\"$(readlink -f "${cloud_hv_kernel}")\""
fi
# The network process's own directory, which its account alone writes.
acc_toml_set "${node_config}" network.audit file "\"${audit_file}\""
if (( worker_probes )); then
  install -m 0755 "${bin}/agentrund" "${worker_binary}" \
    || acc_die "the egress worker executable could not be installed as ${worker_binary}"
  acc_toml_set "${node_config}" network.native.workers binary "\"${worker_binary}\""
  if [[ -n "${AGENTRUN_EGRESS_LOAD_MEMORY_MIB:-}" ]]; then
    acc_toml_set "${node_config}" network.native.workers memory_max_mib "$(( 10#${AGENTRUN_EGRESS_LOAD_MEMORY_MIB} ))"
  fi
fi
cat >> "${node_config}" <<'EOF'

# Every create of this standalone node is audited, and restricted no further
# than the deny set.
[network.default_policy]
deny = []
audit = "metadata"

[network.default_policy.allow]
mode = "unrestricted"
EOF

acc_toml_valid "${node_config}" || acc_die "the node file ${node_config} does not parse"
"${bin}/agentrund" --config "${node_config}" --check > "${report_dir}/check.log" 2>&1 \
  || acc_die "agentrund refuses the configuration: $(tail -2 "${report_dir}/check.log" | tr '\n' ' ')"

# --- helpers -------------------------------------------------------------------------------------

cli() { # <token-file> <arguments...>
  local token="$1"
  shift
  "${bin}/agentrun" --endpoint "${endpoint}" --token-file "${token}" "$@"
}
tenant() { cli "${secrets}/tenant-token" "$@"; }
sandbox_id() { grep -oE "ar1-[0-9a-z]{8}-[0-9a-z]{25}-[0-9a-z]{8}" | head -1; }
succeeds() { # <description> <command...>
  local description="$1"
  shift
  if "$@" >> "${report_dir}/cli.log" 2>&1; then acc_pass "${description}"; else acc_fail "${description}"; fi
}
in_guest() { # <sandbox> <command...>: the command's standard output; its errors go to cli.log
  local id="$1"
  shift
  tenant sandbox exec "${id}" -- "$@" 2>> "${report_dir}/cli.log"
}

start_node() {
  acc_start_node node "${report_dir}/node.log" env RUST_LOG="${ACC_NODE_RUST_LOG:-agentrun=info,warn}" \
    "${bin}/agentrund" --config "${node_config}"
  acc_wait_port "${node_port}" node 240 || return 1
  acc_wait_ready "${node_port}" node 120 || return 1
  acc_wait_templates "${report_dir}/node.log" || return 1
}
last_lines() { # <log> [count]
  tail -"${2:-3}" "$1" 2>/dev/null | tr '\n' ' '
}

asked_file="${report_dir}/create-asked-at" # when the last create was asked, in ms
# One attempt and no retry: a create asked the moment the node reports ready must be served.
# Its refusal goes to standard error, because the caller captures standard output as the id.
create_guest() {
  local answer id
  date +%s%3N > "${asked_file}"
  answer="$(tenant --attempts 1 sandbox create --template acceptance --vcpus 1 --mem-mib 512 2>&1)"
  printf '%s\n' "${answer}" >> "${report_dir}/cli.log"
  id="$(sandbox_id <<< "${answer}")"
  if [[ -z "${id}" ]]; then
    acc_note "the create was refused: ${answer}" >&2
    return 1
  fi
  printf '%s\n' "${id}"
}

since_connected() { # <step>: how long before the create of ${asked_file} the control process was heard
  local line heard asked
  line="$(acc_log_plain "${report_dir}/net.log" | grep -F "a control process is connected" | tail -1)"
  heard="$(date -d "${line%% *}" +%s%3N 2>/dev/null)"
  asked="$(cat "${asked_file}" 2>/dev/null)"
  if [[ -n "${line}" && "${heard}" =~ ^[0-9]+$ && "${asked}" =~ ^[0-9]+$ ]]; then
    acc_note "$1: asked $(( asked - heard )) ms after the network process heard from the control process"
  else
    acc_fail "$1: the network process named no control process that connected"
  fi
}

# Bindings in the node's policy table: one element for each guest generation's IPv4 address,
# each naming the chain of its policy.
bound() {
  nft list map inet "${table}" dispatch4 2>/dev/null | grep -o ' : jump f_' | wc -l
}
# Marks open on the host.
open_marks() {
  nft list set inet "${marks_table}" open 2>/dev/null | grep -o '0x[0-9a-f]\{8\}' | wc -l
}
# Slots the hub lets a guest through.
open_jail_gates() {
  ip netns exec "${hub}" nft list set inet ar_hub guest_open 2>/dev/null \
    | sed -n '/elements/,$p' | grep -o '0x[0-9a-f]\{8\}' | wc -l
}
expect_settled() { # <description> <count> <probe>
  local description="$1" count="$2" probe="$3" actual="" attempt
  for attempt in $(seq 40); do
    actual="$("${probe}")"
    [[ "${actual}" == "${count}" ]] && break
    (( attempt < 40 )) && sleep 0.5
  done
  acc_expect "${description}" "${count}" "${actual}"
}
expect_bound() { # <description> <count>
  expect_settled "$1" "$2" bound
}
# The IPv4 address of the one bound guest.
bound_address() {
  nft list map inet "${table}" dispatch4 2>/dev/null | grep -o '[0-9.]* : jump f_' | head -1 | cut -d' ' -f1
}

IFS= read -r -d '' hub_elements_program <<'PY' || true
import json
import sys


def scalar(value):
    if isinstance(value, dict):
        for key in ("elem", "val"):
            if key in value:
                return scalar(value[key])
        return json.dumps(value, sort_keys=True)
    return str(value)


try:
    document = json.load(sys.stdin)
except ValueError:
    sys.exit(0)
for entry in document.get("nftables", []):
    body = entry.get("map")
    if not body:
        continue
    for element in body.get("elem", []):
        if isinstance(element, list) and len(element) == 2:
            print(scalar(element[0]), scalar(element[1]))
PY

hub_elements() { # <map>: its elements as `key value` lines
  ip netns exec "${hub}" nft -j list map inet ar_hub "$1" 2>/dev/null | python3 -c "${hub_elements_program}"
}
mark_of() { # <address>: the generation mark the hub translates to that address
  hub_elements snat4 | awk -v address="$1" '$2 == address { print $1; exit }'
}
slot_of() { # <address>: the TAP whose generation it is
  local mark
  mark="$(mark_of "$1")"
  [[ -n "${mark}" ]] || return 0
  hub_elements slot_mark | awk -v mark="${mark}" '$2 == mark { print $1; exit }'
}
listener_port_of() { # <address>
  local mark
  mark="$(mark_of "$1")"
  [[ "${mark}" =~ ^[0-9]+$ ]] && echo $(( mark & 0xffff ))
}
tun_descriptors() { # <pid>
  local count=0 fd
  for fd in /proc/"$1"/fd/*; do
    [[ "$(readlink "${fd}" 2>/dev/null)" == /dev/net/tun ]] && count=$(( count + 1 ))
  done
  echo "${count}"
}
same_namespace() { # <pid> <ns>
  local own ns
  own="$(stat -L -c %d:%i "/proc/$1/ns/net" 2>/dev/null)"
  ns="$(stat -L -c %d:%i "/run/netns/$2" 2>/dev/null)"
  if [[ -n "${own}" && "${own}" == "${ns}" ]]; then echo yes; else echo no; fi
}
carrier_changes() { # <TAP>
  ip netns exec "${hub}" cat "/sys/class/net/$1/carrier_changes" 2>/dev/null || echo "?"
}
slot_taps() { # the TAPs of the hub's slots, sorted
  ip netns exec "${hub}" ls /sys/class/net 2>/dev/null | grep '^at' | sort
}
tap_stands() { # <TAP>
  ip netns exec "${hub}" test -e "/sys/class/net/$1" 2>/dev/null
}

IFS= read -r -d '' vmm_pid_program <<'PY' || true
import glob
import json
import os
import sys

sandbox, vms = sys.argv[1], sys.argv[2]
for path in sorted(glob.glob(os.path.join(vms, "*", "owner.json"))):
    try:
        with open(path) as handle:
            manifest = json.load(handle)
    except (OSError, ValueError):
        continue
    if manifest.get("owner_lease", {}).get("sandbox_id") == sandbox:
        print(manifest.get("pid", ""))
        break
PY

# A guest's VMM, from the owner manifest its driver published.
vmm_pid() { # <sandbox>
  python3 -c "${vmm_pid_program}" "$1" "${mount_dir}/node/vms"
}
expect_vmm_holds_its_queue() { # <label> <sandbox> <TAP>
  local label="$1" id="$2" tap="$3" pid
  pid="$(vmm_pid "${id}")"
  if [[ -z "${pid}" ]]; then
    acc_fail "${label}: no owner manifest names ${id}"
    return
  fi
  acc_expect "${label}: its VMM holds one TUN descriptor" 1 "$(tun_descriptors "${pid}")"
  acc_expect "${label}: its VMM runs in the node's empty namespace ${isolated_ns}, outside the hub of its TAP ${tap}" \
    yes "$(same_namespace "${pid}" "${isolated_ns}")"
}
await_exit() { # <pid>
  local attempt
  for attempt in $(seq 120); do
    [[ -d "/proc/$1" ]] || return 0
    sleep 0.25
  done
  return 1
}
metrics() {
  curl -sS -H "Authorization: Bearer $(cat "${secrets}/control-token")" "${endpoint}/metrics" 2>/dev/null
}
metric_value() { # <series>: one series of the control process's metrics, 0 when absent
  metrics | awk -v series="$1" '$1 == series { value = $2; found = 1 } END { print (found ? value : 0) }'
}
node_call() { # <method> <path> <body file or ->: prints the status; the answer is node-call.json
  local body=()
  [[ "$3" == "-" ]] || body=(--data-binary "@$3")
  curl -s --max-time 300 -o "${report_dir}/node-call.json" -w "%{http_code}" -X "$1" \
    -H "Authorization: Bearer $(cat "${secrets}/control-token")" -H "content-type: application/json" \
    ${body[@]+"${body[@]}"} "${endpoint}$2"
}
listed() { # <sandbox>
  if curl -sS -H "Authorization: Bearer $(cat "${secrets}/tenant-token")" "${endpoint}/v1/sandboxes" 2>/dev/null \
    | grep -qF "$1"; then
    echo yes
  else
    echo no
  fi
}

IFS= read -r -d '' audit_program <<'PY' || true
import glob
import json
import sys

audit, sandbox, decision, protocol = sys.argv[1:5]
name = sys.argv[5] if len(sys.argv) > 5 else None
count = 0
for path in glob.glob(audit + ".*"):
    try:
        handle = open(path, errors="replace")
    except OSError:
        continue
    with handle:
        for line in handle:
            try:
                record = json.loads(line)
            except ValueError:
                continue
            if not isinstance(record, dict):
                continue
            if record.get("sandbox") != sandbox or record.get("event") != "decision":
                continue
            if record.get("decision") != decision:
                continue
            if protocol != "any" and record.get("protocol") != protocol:
                continue
            if name is not None and record.get("name") != name:
                continue
            count += 1
print(count)
PY

audit_records() { # <sandbox> <decision> <protocol> [name]
  python3 -c "${audit_program}" "${audit_file}" "$@"
}
# The DNS flows the node's egress workers allowed, read from each worker's metrics socket beside
# its management socket.
egress_dns_allowed() {
  local sock n total=0
  for sock in "${mount_dir}/run"/net/e/*/management.sock; do
    [[ -S "${sock}" ]] || continue
    n="$(curl --max-time 5 -sS --fail --unix-socket "${sock%.sock}.metrics" http://localhost/metrics 2> /dev/null \
      | awk '/^agentrun_egress_flows_total\{/ && /"dns"/ && /"allowed"/ { s += $NF } END { printf "%d", s }')"
    total=$(( total + ${n:-0} ))
  done
  echo "${total}"
}
udp_received() {
  if [[ -f "${report_dir}/udp-received.log" ]]; then wc -l < "${report_dir}/udp-received.log"; else echo 0; fi
}

# --- the guest probes ----------------------------------------------------------------------------

# The first program: the allowed name resolves and its address is reached; each refused
# destination, UDP target and ICMP target stays silent. The silent checks run at once, so the
# probe takes about one timeout however many addresses the host has.
IFS= read -r -d '' egress_probe <<'PY' || true
import os
import socket
import struct
import sys
import time
from concurrent.futures import ThreadPoolExecutor

name = sys.argv[1]
denied, udp_targets, icmp_targets = [], [], []
for target in sys.argv[2:]:
    if target.startswith("udp:"):
        udp_targets.append(target[4:])
    elif target.startswith("icmp:"):
        icmp_targets.append(target[5:])
    else:
        denied.append(target)


def split(target):
    host, port = target.rsplit(":", 1)
    return host.strip("[]"), int(port)


def checksum(data):
    if len(data) % 2:
        data += b"\0"
    total = sum(struct.unpack("!%dH" % (len(data) // 2), data))
    total = (total >> 16) + (total & 0xFFFF)
    total += total >> 16
    return ~total & 0xFFFF


resolved = None
try:
    infos = socket.getaddrinfo(name, None, socket.AF_INET, socket.SOCK_STREAM)
    resolved = infos[0][4][0] if infos else None
    if resolved:
        print(f"PASS the guest resolves {name}", flush=True)
    else:
        print(f"FAIL the guest resolves {name}: no address", flush=True)
except OSError as error:
    print(f"FAIL the guest resolves {name}: {error}", flush=True)

# The host's own way out may lose packets: a time-out is tried again, any other end is the answer.
def reaches(tries):
    for left in range(tries - 1, -1, -1):
        try:
            with socket.create_connection((resolved, 80), timeout=8) as stream:
                stream.settimeout(8)
                stream.sendall(f"HEAD / HTTP/1.0\r\nHost: {name}\r\n\r\n".encode())
                answer = stream.recv(64)
        except socket.timeout as error:
            if left:
                continue
            return f"{error} {tries} times"
        except OSError as error:
            return str(error)
        return None if answer.startswith(b"HTTP/") else f"answered {answer!r}"


reason = "no address" if resolved is None else reaches(5)
if reason is None:
    print(f"PASS the guest reaches {name}", flush=True)
else:
    print(f"FAIL the guest reaches {name}: {reason}", flush=True)


def refused(target):
    host, port = split(target)
    answer = b""
    try:
        with socket.create_connection((host, port), timeout=3) as stream:
            stream.settimeout(3)
            stream.sendall(f"HEAD / HTTP/1.0\r\nHost: {host}\r\n\r\n".encode())
            answer = stream.recv(64)
    except OSError:
        answer = b""
    if not answer:
        return f"PASS the guest is refused {target}"
    return f"FAIL the guest is refused {target}: answered {answer!r}"


def udp_silent(target):
    host, port = split(target)
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as datagram:
            datagram.settimeout(2)
            datagram.sendto(b"from-the-guest", (host, port))
            try:
                answer = datagram.recv(65535)
            except socket.timeout:
                return f"PASS the guest gets no UDP answer from {target}"
            except OSError:
                return f"PASS the guest gets no UDP answer from {target}"
            return f"FAIL the guest gets no UDP answer from {target}: answered {answer[:32]!r}"
    except OSError as error:
        return f"PASS the guest gets no UDP answer from {target} ({error})"


def icmp_silent(host):
    # One echo on a raw socket. Anything that answers within 2 s fails, whatever its source (a
    # reply the node forwarded back through another address is still an answer), and so does a
    # socket or a send the guest cannot make: the guest must be able to send and get nothing.
    header = struct.pack("!BBHHH", 8, 0, 0, 0x1234, 1)
    packet = struct.pack("!BBHHH", 8, 0, checksum(header + b"ping"), 0x1234, 1) + b"ping"
    answer = b""
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_RAW, socket.IPPROTO_ICMP) as raw:
            raw.settimeout(2)
            raw.sendto(packet, (host, 0))
            try:
                answer = raw.recv(128)
            except OSError:
                answer = b""
    except OSError as error:
        return f"FAIL the guest can send ICMP to {host}: {error}"
    if answer:
        return f"FAIL the guest gets no ICMP answer from {host}: answered {answer!r}"
    return f"PASS the guest gets no ICMP answer from {host}"


with ThreadPoolExecutor(max_workers=64) as pool:
    futures = [pool.submit(refused, target) for target in denied]
    futures += [pool.submit(udp_silent, target) for target in udp_targets]
    futures += [pool.submit(icmp_silent, host) for host in icmp_targets]
    for future in futures:
        try:
            print(future.result(), flush=True)
        except Exception as error:  # a check that died is reported, not lost
            print(f"FAIL a check of the guest died: {error!r}", flush=True)
sys.stdout.flush()
os._exit(0)
PY

# The second program: for IPv4 then IPv6, a small and a fragmented datagram, a 64 KiB stream
# and a 3000-byte echo to the witness, each of which must come back whole.
IFS= read -r -d '' witness_probe <<'PY' || true
import os
import socket
import struct
import sys
import time

v4, v6, port = sys.argv[1], sys.argv[2], int(sys.argv[3])


def checksum(data):
    if len(data) % 2:
        data += b"\0"
    total = sum(struct.unpack("!%dH" % (len(data) // 2), data))
    total = (total >> 16) + (total & 0xFFFF)
    total += total >> 16
    return ~total & 0xFFFF


def report(passed, text, detail):
    if passed:
        print(f"PASS {text}", flush=True)
    else:
        print(f"FAIL {text}: {detail}", flush=True)


def datagram(family, address, size):
    payload = os.urandom(size)
    try:
        with socket.socket(family, socket.SOCK_DGRAM) as udp:
            udp.settimeout(3)
            udp.sendto(payload, (address, port))
            answer = udp.recv(65535)
        return answer == payload, f"answered {len(answer)} of {size} bytes"
    except OSError as error:
        return False, str(error) or repr(error)


def stream(family, address):
    size = 65536
    payload = os.urandom(size)
    received = b""
    try:
        with socket.socket(family, socket.SOCK_STREAM) as tcp:
            tcp.settimeout(5)
            tcp.connect((address, port))
            tcp.sendall(payload)
            tcp.shutdown(socket.SHUT_WR)
            while len(received) < size:
                chunk = tcp.recv(65536)
                if not chunk:
                    break
                received += chunk
        return received == payload, f"answered {len(received)} of {size} bytes"
    except OSError as error:
        return False, str(error) or repr(error)


def echo(family, address):
    size = 3000
    payload = os.urandom(size)
    ident = os.getpid() & 0xFFFF
    try:
        if family == socket.AF_INET:
            raw = socket.socket(socket.AF_INET, socket.SOCK_RAW, socket.IPPROTO_ICMP)
            header = struct.pack("!BBHHH", 8, 0, 0, ident, 1)
            packet = struct.pack("!BBHHH", 8, 0, checksum(header + payload), ident, 1) + payload
            reply_type = 0
        else:
            raw = socket.socket(socket.AF_INET6, socket.SOCK_RAW, socket.IPPROTO_ICMPV6)
            packet = struct.pack("!BBHHH", 128, 0, 0, ident, 1) + payload
            reply_type = 129
    except OSError as error:
        return False, str(error) or repr(error)
    with raw:
        try:
            raw.sendto(packet, (address, 0))
            deadline = time.monotonic() + 3
            while True:
                left = deadline - time.monotonic()
                if left <= 0:
                    return False, "timed out"
                raw.settimeout(left)
                data = raw.recv(65535)
                if family == socket.AF_INET:
                    data = data[(data[0] & 0x0F) * 4:]
                if len(data) < 8:
                    continue
                kind, _, _, got, _ = struct.unpack("!BBHHH", data[:8])
                if kind != reply_type or got != ident:
                    continue
                body = data[8:]
                return body == payload, f"answered {len(body)} of {size} bytes"
        except OSError as error:
            return False, str(error) or repr(error)


for family, address, label in ((socket.AF_INET, v4, "IPv4"), (socket.AF_INET6, v6, "IPv6")):
    passed, detail = datagram(family, address, 64)
    report(passed, f"UDP over {label} reaches the witness and comes back", detail)
    passed, detail = datagram(family, address, 3000)
    report(passed, f"a 3000-byte UDP datagram over {label} travels as fragments both ways", detail)
    passed, detail = stream(family, address)
    report(passed, f"TCP over {label} carries 64 KiB to the witness and back", detail)
    passed, detail = echo(family, address)
    report(passed, f"a 3000-byte ICMP echo over {label} is answered", detail)
PY

# Records each PASS and FAIL line of a probe's answer and counts them in probe_lines. With
# invert 1, the IPv4 lines of the witness probe are judged the other way round: under a deny
# file that names the witness's IPv4 address, a reach is the failure. With invert 2 only the
# IPv4 echo is: the kernel carries it, under the file the control process read at its start,
# while a worker that started under the earlier file still carries the guest's TCP and UDP.
probe_lines=0
record_probe_lines() { # <label> <answer> <invert>
  local label="$1" answer="$2" invert="$3" line
  while IFS= read -r line; do
    case "${line}" in
      PASS*)
        probe_lines=$(( probe_lines + 1 ))
        if (( invert == 1 )) && [[ "${line}" == *IPv4* ]]; then
          acc_fail "${label}: the new deny file does not hold: ${line#PASS }"
        elif (( invert == 2 )) && [[ "${line}" == *"ICMP echo over IPv4"* ]]; then
          acc_fail "${label}: the kernel's rules do not hold the new deny file: ${line#PASS }"
        else
          acc_pass "${label}: ${line#PASS }"
        fi
        ;;
      FAIL*)
        probe_lines=$(( probe_lines + 1 ))
        if (( invert == 1 )) && [[ "${line}" == *IPv4* ]]; then
          acc_pass "${label}: the new deny file holds: ${line#FAIL }"
        elif (( invert == 2 )) && [[ "${line}" == *"ICMP echo over IPv4"* ]]; then
          acc_pass "${label}: the kernel's rules hold the new deny file: ${line#FAIL }"
        else
          acc_fail "${label}: ${line#FAIL }"
        fi
        ;;
    esac
  done <<< "${answer}"
}
run_probes() { # <label> <sandbox> <invert>
  local label="$1" id="$2" invert="$3" answer1 answer2 expected
  answer1="$(tenant sandbox exec "${id}" -- python3 -c "${egress_probe}" "${allowed_name}" \
    "${denied[@]}" "${udp_targets[@]}" "${icmp_targets[@]}" 2>&1)"
  answer2="$(tenant sandbox exec "${id}" -- python3 -c "${witness_probe}" "${witness_v4}" "${witness_v6}" \
    "${witness_port}" 2>&1)"
  printf '== %s %s\n%s\n%s\n' "${label}" "${id}" "${answer1}" "${answer2}" >> "${report_dir}/probe.log"
  probe_lines=0
  record_probe_lines "${label}" "${answer1}" 0
  record_probe_lines "${label}" "${answer2}" "${invert}"
  expected=$(( 2 + ${#denied[@]} + ${#udp_targets[@]} + ${#icmp_targets[@]} + witness_checks ))
  (( probe_lines == expected )) || acc_fail "${label}: the probe reported ${probe_lines} of ${expected} checks"
}
egress() { # <label> <sandbox>
  local before after
  before="$(udp_received)"
  run_probes "$1" "$2" 0
  sleep 0.3
  after="$(udp_received)"
  acc_expect "$1: the host received no datagram from the guest" "${before}" "${after}"
}
witness_denied_v4() { # <label> <sandbox>: a guest whose worker and kernel rules hold a deny file naming the witness
  run_probes "$1" "$2" 1
}
witness_kept_v4() { # <label> <sandbox>: a guest that ran before a start under such a file
  run_probes "$1" "$2" 2
}
# The worker versions the node has made active: each is the line it logs when a group of a
# changed executable, settings or deny file is prepared, from which that version takes the
# executions placed.
worker_versions() {
  local count
  count="$(grep -c "an egress worker version takes the executions placed from now on" "${report_dir}/node.log" 2>/dev/null)"
  echo "${count:-0}"
}
await_worker_version() { # <count> <what changed>
  local count="$1" attempt
  for attempt in $(seq 120); do
    (( $(worker_versions) >= count )) && break
    sleep 0.25
  done
  acc_expect "a worker version of $2 takes the executions placed from now on" "${count}" "$(worker_versions)"
}

IFS= read -r -d '' gateway_probe <<'PY' || true
import socket
import struct

gateway = None
for line in open("/proc/net/route").read().splitlines()[1:]:
    fields = line.split()
    if fields[1] == "00000000":
        gateway = socket.inet_ntoa(struct.pack("<L", int(fields[2], 16)))
for line in open("/proc/net/arp").read().splitlines()[1:]:
    fields = line.split()
    if fields[0] == gateway:
        print(fields[2], fields[3])
PY

# Flags 0x6 are complete and permanent; 02:53:42:00:00:01 is the node's default gateway MAC,
# which every jail presents.
gateway_check() { # <description> <sandbox>
  acc_expect "$1" "0x6 02:53:42:00:00:01" "$(in_guest "$2" python3 -c "${gateway_probe}")"
}

transport_check() { # <description> <sandbox> <log name>
  if (( transport_probes )); then
    succeeds "$1" scripts/egress-protocol-probe.sh check "${bin}/agentrun" "${endpoint}" \
      "${secrets}/tenant-token" "$2" "${witness_v4}" "${witness_v6}" "${report_dir}/$3"
  elif (( transport_unported )); then
    acc_unported "$1" "AgentRun builds no agentrun-bench-quic-transport"
  fi
}

# A program started detached in a guest: the outer program starts the probe in a session of its
# own, writing /tmp/<name>.jsonl, and waits up to 5 s for /tmp/<name>.ready.
IFS= read -r -d '' detach_program <<'PY' || true
import os
import subprocess
import sys
import time

name, probe = sys.argv[1], sys.argv[2]
output = open(f"/tmp/{name}.jsonl", "wb")
subprocess.Popen([sys.executable, "-u", "-c", probe] + sys.argv[3:], start_new_session=True,
                 stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.STDOUT, close_fds=True)
deadline = time.time() + 5
while time.time() < deadline:
    if os.path.exists(f"/tmp/{name}.ready"):
        print("started")
        sys.exit(0)
    time.sleep(0.1)
print("did not start")
sys.exit(1)
PY

# Stops a detached program: creates /tmp/<name>.stop, waits up to 10 s for /tmp/<name>.done and
# prints its output.
IFS= read -r -d '' collect_program <<'PY' || true
import os
import sys
import time

name = sys.argv[1]
open(f"/tmp/{name}.stop", "w").close()
deadline = time.time() + 10
while time.time() < deadline and not os.path.exists(f"/tmp/{name}.done"):
    time.sleep(0.1)
if not os.path.exists(f"/tmp/{name}.done"):
    sys.exit(1)
with open(f"/tmp/{name}.jsonl") as handle:
    sys.stdout.write(handle.read())
PY

# Real DNS and TCP flows, every 0.5 s for up to 240 s or until the stop file exists.
IFS= read -r -d '' continuity_probe <<'PY' || true
import json
import os
import socket
import struct
import sys
import time

name, witness, port = sys.argv[1], sys.argv[2], int(sys.argv[3])
resolver = None
for line in open("/etc/resolv.conf"):
    fields = line.split()
    if len(fields) >= 2 and fields[0] == "nameserver":
        resolver = fields[1]
        break
query = struct.pack(">HHHHHH", 0x5EED, 0x0100, 1, 0, 0, 0)
for label in name.rstrip(".").split("."):
    query += bytes([len(label)]) + label.encode()
query += b"\x00" + struct.pack(">HH", 1, 1)
family = socket.AF_INET6 if resolver and ":" in resolver else socket.AF_INET
payload = b"\x00continuity"
open("/tmp/egress-continuity.ready", "w").close()
began = time.monotonic()
while time.monotonic() - began < 240 and not os.path.exists("/tmp/egress-continuity.stop"):
    elapsed = round(time.monotonic() - began, 3)
    try:
        assert resolver, "no nameserver in /etc/resolv.conf"
        with socket.socket(family, socket.SOCK_DGRAM) as udp:
            udp.settimeout(2)
            udp.sendto(query, (resolver, 53))
            reply = udp.recv(4096)
        assert len(reply) >= 12, f"a reply of {len(reply)} bytes"
        ident, flags, _, answers = struct.unpack(">HHHH", reply[:8])
        assert ident == 0x5EED, "the reply does not echo the query's id"
        assert flags & 0x000F == 0, f"rcode {flags & 0x000F}"
        assert answers > 0, "no answer"
        with socket.create_connection((witness, port), timeout=2) as tcp:
            tcp.settimeout(2)
            tcp.sendall(payload)
            echoed = b""
            while len(echoed) < len(payload):
                chunk = tcp.recv(len(payload) - len(echoed))
                if not chunk:
                    break
                echoed += chunk
        assert echoed == payload, f"the witness echoed {echoed!r}"
        print(json.dumps({"elapsed": elapsed, "ok": True}), flush=True)
    except Exception as error:
        print(json.dumps({"elapsed": elapsed, "ok": False, "error": repr(error)}), flush=True)
    time.sleep(0.5)
open("/tmp/egress-continuity.done", "w").close()
PY

IFS= read -r -d '' continuity_verdict_program <<'PY' || true
import json
import sys

path, duration = sys.argv[1], float(sys.argv[2])
rows = []
for line in open(path):
    line = line.strip()
    if line.startswith("{"):
        try:
            rows.append(json.loads(line))
        except ValueError:
            pass
elapsed = [row.get("elapsed", 0.0) for row in rows]
gaps = [later - earlier for earlier, later in zip(elapsed, elapsed[1:])]
reasons = []
if len(rows) < 10:
    reasons.append(f"{len(rows)} rows")
failed = [row for row in rows if not row.get("ok")]
if failed:
    reasons.append(f"{len(failed)} failed rows, first {failed[0]}")
if rows and elapsed[-1] < duration - 3:
    reasons.append(f"the last row at {elapsed[-1]} s of {duration} s")
if gaps and max(gaps) >= 8:
    reasons.append(f"a gap of {max(gaps):.1f} s")
print("ok" if not reasons else "; ".join(reasons))
PY

IFS= read -r -d '' refused_probe <<'PY' || true
import socket
import sys

try:
    socket.getaddrinfo(sys.argv[1], 80)
except OSError:
    print("refused")
else:
    print("unexpectedly resolved")
PY

live_refused() { # <description>
  acc_expect "$1" refused "$(in_guest "${policy_guest}" python3 -c "${refused_probe}" "${allowed_name}")"
}

IFS= read -r -d '' live_update_program <<'PY' || true
import hashlib
import json
import pathlib
import sys

root = pathlib.Path(sys.argv[1])
mode, request_id, operation_id = sys.argv[2], sys.argv[3], sys.argv[4]
document = json.loads((root / "node-call.json").read_text())
record = document.get("sandbox", document)
network = {key: record["effective_network"][key] for key in (
    "egress_mode", "required_capabilities", "adapter_profile_version", "inspection", "policy")}
network["inline"] = json.loads((root / f"live-{mode}.json").read_text())
network["policy"]["inline_digest"] = json.loads((root / f"compiled-{mode}.json").read_text())["digest"]
body = {
    "mutation": {"request_id": request_id, "operation_id": operation_id,
                 "operation_digest": "sha256:" + hashlib.sha256(operation_id.encode()).hexdigest(),
                 "tenant_id": record["tenant_id"]},
    "expected_instance": record["owner"],
    "run": {"tenancy": record["tenancy"], "execution_id": record["execution_id"]},
    "expected_revision": record["effective_network"]["binding_revision"],
    "network": network, "budget_ms": 10000,
}
(root / "live-update.json").write_text(json.dumps(body, indent=2) + "\n")
PY

live_update() { # <mode>
  local mode="$1"
  acc_expect "read the live binding before ${mode}" 200 \
    "$(node_call GET "/internal/v1/sandboxes/${policy_guest}?tenant_id=${tenant_name}" -)"
  python3 -c "${live_update_program}" "${report_dir}" "${mode}" "$(acc_uuid_v7)" "$(acc_uuid_v7)" \
    || acc_fail "the live update body for ${mode} could not be built from the guest's record"
  acc_expect "activate ${mode} policy" 200 \
    "$(node_call PUT "/internal/v1/sandboxes/${policy_guest}/network-policy" "${report_dir}/live-update.json")"
  acc_expect "${mode} is observed applied" applied "$(acc_json "${report_dir}/node-call.json" phase)"
  cp "${report_dir}/node-call.json" "${report_dir}/live-${mode}-status.json"
}

IFS= read -r -d '' revision_program <<'PY' || true
import json
import sys

try:
    document = json.load(open(sys.argv[1]))
    record = document.get("sandbox", document)
    print(record["effective_network"]["binding_revision"])
except (OSError, ValueError, KeyError, TypeError, AttributeError):
    print("")
PY

binding_revision() {
  node_call GET "/internal/v1/sandboxes/${policy_guest}?tenant_id=${tenant_name}" - > /dev/null
  python3 -c "${revision_program}" "${report_dir}/node-call.json"
}

timings() {
  metrics | grep -E '^agentrun_(operation|phase)_duration_seconds_(sum|count)\{' | awk '{ print $1, $2 }'
}

IFS= read -r -d '' timing_summary_program <<'PY' || true
import sys


def read(path):
    values = {}
    try:
        for line in open(path):
            fields = line.split()
            if len(fields) == 2:
                try:
                    values[fields[0]] = float(fields[1])
                except ValueError:
                    pass
    except OSError:
        pass
    return values


before, after = read(sys.argv[1]), read(sys.argv[2])
lines = []
for series, count in after.items():
    if "_count{" not in series:
        continue
    samples = count - before.get(series, 0.0)
    if samples <= 0:
        continue
    total = series.replace("_count{", "_sum{", 1)
    mean = (after.get(total, 0.0) - before.get(total, 0.0)) / samples * 1e6
    name = series
    if name.startswith("agentrun_"):
        name = name[len("agentrun_"):]
    name = name.replace("_duration_seconds_count", "", 1)
    lines.append(f"timing {name}: {int(samples)} samples, mean {mean:.0f} us")
for line in sorted(lines):
    print(line)
PY

timing_summary() { # <before> <after>
  python3 -c "${timing_summary_program}" "$1" "$2"
}
note_lines() { # <text>: each line a note
  local line
  while IFS= read -r line; do
    [[ -n "${line}" ]] && acc_note "${line}"
  done <<< "$1"
}

IFS= read -r -d '' admission_rows_program <<'PY' || true
import glob
import os
import sqlite3
import sys

count = 0
for shard in glob.glob(os.path.join(sys.argv[1], "live-*.sqlite")):
    store = sqlite3.connect("file:" + shard + "?mode=ro", uri=True)
    count += store.execute("SELECT COUNT(*) FROM native_admissions").fetchone()[0]
    store.close()
print(count)
PY

admission_rows() {
  python3 -c "${admission_rows_program}" "${mount_dir}/node/live" 2>> "${report_dir}/cli.log" || echo "?"
}

IFS= read -r -d '' warm_bodies_program <<'PY' || true
import json
import pathlib
import sys

root = pathlib.Path(sys.argv[1])
node_id, instance_uid, tenant = sys.argv[2], sys.argv[3], sys.argv[4]
ids = iter(sys.argv[5:10])
document = json.loads((root / "model-record.json").read_text())
record = document.get("sandbox", document)
instance = {"node_id": node_id, "instance_uid": instance_uid}
key = "egress-drill-stock"
network = {key: record["effective_network"][key] for key in (
    "egress_mode", "required_capabilities", "adapter_profile_version", "inspection", "policy")}
create = {
    "request_id": next(ids),
    "expected_instance": instance,
    "resources": record["resources"],
    "workload": {
        "tenant_id": tenant,
        "start": {"kind": "boot_configured", "template_ref": "acceptance", "warm": {"key": key}},
        "budget_ms": 120000,
        "effective_lifecycle": record["effective_lifecycle"],
        "network": network,
        "labels": {},
        "class": "latency_sensitive",
        "limits": {"disk": None, "egress": None},
        "remote_memory": ["device"],
        "rootfs": ["served", "assembled"],
        "archive_target": "none",
    },
}


def take():
    return {"request_id": next(ids), "expected_instance": instance, "operation_id": next(ids),
            "tenant_id": tenant, "key": key, "resources": record["resources"],
            "effective_lifecycle": record["effective_lifecycle"], "network": network,
            "labels": {}}


(root / "warm-create-body.json").write_text(json.dumps(create, indent=2) + "\n")
(root / "warm-take-1-body.json").write_text(json.dumps(take(), indent=2) + "\n")
(root / "warm-take-2-body.json").write_text(json.dumps(take(), indent=2) + "\n")
PY

# --- the node's processes ------------------------------------------------------------------------

acc_start_remote node "${report_dir}/remote.log" "${bin}/agentrund" "${node_config}"
acc_wait_remote "${mount_dir}/run" node-remote 120 \
  || acc_die "the remote process did not serve: $(last_lines "${report_dir}/remote.log")"
acc_start_net node "${report_dir}/net.log" "${bin}/agentrund" "${node_config}"
acc_wait_net "${mount_dir}/run" node-net 60 \
  || acc_die "the network process did not serve: $(last_lines "${report_dir}/net.log")"
start_node || acc_die "the node did not serve: $(last_lines "${report_dir}/node.log")"

# The names of the node's network, read once from the line the node logs at its start.
names_line="$(acc_log_plain "${report_dir}/node.log" | grep -h "the node's marks are claimed and its hub is ensured" | tail -1)"
names_node="$(acc_toml_get "${node_config}" node node_id "")"
hub="$(sed -n 's/.* hub=\([^ ]*\).*/\1/p' <<< "${names_line}")"
[[ -n "${hub}" && -n "${names_node}" ]] \
  || acc_die "the node did not log the names of its native network: $(last_lines "${report_dir}/node.log")"
table="ar_policy_${names_node}"
link_prefix="at${hub#arhub-}"
marks_table="ar_marks_${names_node}"
isolated_ns="ariso-${hub#arhub-}"
acc_note "native network: hub ${hub}, tables ${table} and ${marks_table}, TAPs ${link_prefix}..., VMMs in ${isolated_ns}"

# --- the witnesses -------------------------------------------------------------------------------

# The host's UDP witness: one line for each datagram it hears.
IFS= read -r -d '' udp_witness_program <<'PY' || true
import socket
import sys

port, path = int(sys.argv[1]), sys.argv[2]
server = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
server.bind(("0.0.0.0", port))
with open(path, "a", buffering=1) as log:
    while True:
        data, peer = server.recvfrom(65535)
        log.write(f"{peer[0]} {data!r}\n")
PY
: > "${report_dir}/udp-received.log"
python3 -c "${udp_witness_program}" "${udp_port}" "${report_dir}/udp-received.log" \
  >> "${report_dir}/udp-witness.log" 2>&1 &
udp_witness=$!

# The witness network: a namespace of the drill's own beside the host, where a program echoes
# what a guest sends over UDP, TCP and ICMP of both families.
IFS= read -r -d '' witness_server_program <<'PY' || true
import json
import socket
import sys
import threading
import time

v4, v6, port = sys.argv[1], sys.argv[2], int(sys.argv[3])


def datagrams(family, address):
    server = socket.socket(family, socket.SOCK_DGRAM)
    if family == socket.AF_INET6:
        server.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 1)
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind((address, port))
    while True:
        data, peer = server.recvfrom(65535)
        if data.startswith(b"\x00ar1-"):
            print(json.dumps({"collision_request": data[1:].decode(errors="replace"),
                              "peer": list(peer[:2]), "local": address, "time": time.time()}),
                  flush=True)
        try:
            server.sendto(data, peer)
        except OSError:
            pass


def echo(connection):
    with connection:
        while True:
            try:
                chunk = connection.recv(65536)
            except OSError:
                return
            if not chunk:
                return
            try:
                connection.sendall(chunk)
            except OSError:
                return


def streams(family, address):
    server = socket.socket(family, socket.SOCK_STREAM)
    if family == socket.AF_INET6:
        server.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 1)
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind((address, port))
    server.listen(64)
    while True:
        connection, _ = server.accept()
        threading.Thread(target=echo, args=(connection,), daemon=True).start()


for target in (datagrams, streams):
    for family, address in ((socket.AF_INET, v4), (socket.AF_INET6, v6)):
        threading.Thread(target=target, args=(family, address), daemon=True).start()
print("serving", flush=True)
while True:
    time.sleep(3600)
PY

witness_up() {
  if [[ -e "/run/netns/${witness_ns}" ]] || ip link show "${witness_link}" > /dev/null 2>&1; then
    acc_note "a free plane does not prove ownership of a pre-existing witness: ${witness_ns} or ${witness_link} exists"
    return 1
  fi
  witness_owned=1
  ip netns add "${witness_ns}" \
    && ip link add "${witness_link}" type veth peer name negwp netns "${witness_ns}" \
    && ip addr add "198.51.100.$(( 4 * ACC_SLOT + 1 ))/30" dev "${witness_link}" \
    && ip addr add "2001:db8:5e:${ACC_SLOT}::1/64" dev "${witness_link}" nodad \
    && ip link set "${witness_link}" up \
    && ip -n "${witness_ns}" addr add "${witness_v4}/30" dev negwp \
    && ip -n "${witness_ns}" addr add "${witness_v6}/64" dev negwp nodad \
    && ip -n "${witness_ns}" link set lo up \
    && ip -n "${witness_ns}" link set negwp up \
    && ip -n "${witness_ns}" route add default via "198.51.100.$(( 4 * ACC_SLOT + 1 ))" \
    && ip -n "${witness_ns}" -6 route add default via "2001:db8:5e:${ACC_SLOT}::1" \
    || return 1
  ip netns exec "${witness_ns}" python3 -c "${witness_server_program}" "${witness_v4}" "${witness_v6}" \
    "${witness_port}" > "${report_dir}/witness.log" 2>&1 &
  witness_server=$!
}
witness_down() {
  (( witness_owned )) || return 0
  [[ -n "${witness_server}" ]] && kill "${witness_server}" 2>/dev/null
  ip netns del "${witness_ns}" 2>/dev/null
  ip link del "${witness_link}" 2>/dev/null
  witness_owned=0
}

trap 'kill "${udp_witness}" 2>/dev/null; witness_down; teardown' EXIT
witness_up || acc_die "the witness network ${witness_ns} could not be made"

if (( transport_probes )); then
  if [[ ! -x "${bin}/agentrun-bench-quic-transport" ]]; then
    acc_unported "the transport probes' protocol targets" "AgentRun builds no agentrun-bench-quic-transport, the QUIC peer and client the probes run"
    transport_probes=0
    transport_unported=1
  else
    acc_start protocol-targets "${report_dir}/protocol-targets.log" scripts/egress-protocol-probe.sh serve \
      "${witness_ns}" "${witness_v4}" "${witness_v6}" "${report_dir}/protocol-targets" \
      "${bin}/agentrun-bench-quic-transport"
    targets_ready=0
    for _ in $(seq 100); do
      if grep -q "serving protocol targets" "${report_dir}/protocol-targets.log" 2>/dev/null; then
        targets_ready=1
        break
      fi
      sleep 0.1
    done
    (( targets_ready )) || acc_die "protocol targets did not become ready"
  fi
fi

# The witnesses are shown to work before any guest is asked.
for _ in $(seq 50); do
  grep -q serving "${report_dir}/witness.log" 2>/dev/null && break
  sleep 0.1
done
IFS= read -r -d '' host_datagram_program <<'PY' || true
import socket
import sys

address, port, payload = sys.argv[1], int(sys.argv[2]), sys.argv[3].encode()
family = socket.AF_INET6 if ":" in address else socket.AF_INET
with socket.socket(family, socket.SOCK_DGRAM) as udp:
    udp.settimeout(2)
    udp.sendto(payload, (address, port))
    if len(sys.argv) > 4:
        try:
            print(udp.recv(65535).decode(errors="replace"))
        except OSError as error:
            print(f"no answer: {error}")
PY
acc_expect "the witness network ${witness_ns} answers from the host" "witness" \
  "$(python3 -c "${host_datagram_program}" "${witness_v4}" "${witness_port}" witness answer)"
sleep 0.5
for target in "${udp_targets[@]}"; do
  target="${target#udp:}"
  python3 -c "${host_datagram_program}" "${target%:*}" "${target##*:}" control
done
sleep 0.5
acc_expect "the witness hears the host's own datagrams to its addresses" "${#udp_targets[@]}" "$(udp_received)"
: > "${report_dir}/udp-received.log"

# --- the steps -----------------------------------------------------------------------------------

expect_bound "no guest is bound before one is created" 0
if (( collision_only )); then
  worker_resource_population
  exit 0
fi

# A first guest.
first="$(create_guest)" || acc_die "a sandbox did not boot"
acc_pass "${first} booted"
since_connected "${first}'s create"
expect_bound "the guest is bound in the node's table while it runs" 1

# The gateway is a permanent neighbour before the guest sent anything.
gateway_check "${first}: its gateway is a permanent neighbour" "${first}"
egress "at boot" "${first}"
transport_check "guest SSH, MySQL/TLS and QUIC probes at boot" "${first}" protocol-boot.log
dns_allowed="$(egress_dns_allowed)"
if (( dns_allowed > 0 )); then
  acc_pass "the node's resolver allowed the guest's lookups (${dns_allowed} DNS flows allowed)"
else
  acc_fail "no egress worker counts an allowed DNS flow (agentrun_egress_flows_total)"
fi

# The audit.
for _ in $(seq 20); do
  (( $(audit_records "${first}" deny any) >= ${#denied[@]} )) && break
  sleep 0.25
done
acc_expect "the audit file is the network process's alone" "600" "$(stat -c %a "${audit_file}".* 2>/dev/null | sort -u)"
if (( $(audit_records "${first}" allow dns "${allowed_name}") > 0 )); then
  acc_pass "the audit records ${first}'s lookup of ${allowed_name}"
else
  acc_fail "the audit holds no allowed lookup of ${allowed_name} by ${first}"
fi
if (( $(audit_records "${first}" allow http "${allowed_name}") > 0 )); then
  acc_pass "the audit records ${first}'s request to ${allowed_name}"
else
  acc_fail "the audit holds no allowed request to ${allowed_name} by ${first}"
fi
refusals="$(audit_records "${first}" deny any)"
if (( refusals >= ${#denied[@]} )); then
  acc_pass "the audit records ${refusals} refusals of ${first}, one or more for each of ${#denied[@]} refused destinations"
else
  acc_fail "the audit records ${refusals} refusals of ${first}, fewer than the ${#denied[@]} refused destinations"
fi
cat "${audit_file}".* > "${report_dir}/egress-audit.jsonl" 2>/dev/null

# Pause and resume give the guest a new interface.
succeeds "pause ${first}" tenant sandbox pause "${first}"
expect_bound "a paused guest holds no binding" 0
succeeds "resume ${first}" tenant sandbox resume "${first}"
expect_bound "the resumed guest is bound again" 1
gateway_check "${first}: its gateway is still a permanent neighbour after the resume" "${first}"
egress "after the resume" "${first}"
transport_check "guest SSH, MySQL/TLS and QUIC probes after resume" "${first}" protocol-resume.log

# The VMM holds its slot's queue.
first_jail="$(slot_of "$(bound_address)")"
[[ -n "${first_jail}" ]] || acc_fail "the slot of ${first} was not found"
expect_vmm_holds_its_queue "after the resume" "${first}" "${first_jail}"
first_vmm="$(vmm_pid "${first}")"
first_carrier="$(carrier_changes "${first_jail}")"

# The control process restarts; a create is asked the moment it is ready.
acc_stop_checked node
start_node || acc_die "the node did not listen after its restart: $(last_lines "${report_dir}/node.log")"
second="$(create_guest)" || acc_die "a second sandbox did not boot right after the restart"
acc_pass "${second} booted beside ${first}"
since_connected "${second}'s create, right after the control process restarted"
expect_bound "the first guest is still bound after the node restarted, and the second joined it" 2
egress "after the node restarted" "${first}"
egress "the second guest" "${second}"

# The control process is killed: it records no slot, and its guests run on.
taps_before="$(slot_taps)"
guests_before="$(vmm_pid "${first}") $(vmm_pid "${second}")"
acc_crash node
start_node || acc_die "the node did not listen after it was killed: $(last_lines "${report_dir}/node.log")"
expect_bound "both guests are still bound after the node was killed" 2
acc_expect "both guests run on in their VMMs" "${guests_before}" "$(vmm_pid "${first}") $(vmm_pid "${second}")"
acc_expect "the first guest keeps its TAP" yes "$(tap_stands "${first_jail}" && echo yes || echo no)"
egress "after the node was killed" "${first}"
egress "the second guest after the node was killed" "${second}"
stale_taps() { # the TAPs that stood before the kill and serve no slot of the hub now
  comm -12 <(echo "${taps_before}") <(comm -23 <(slot_taps) <(hub_elements slot_mark | cut -d' ' -f1 | sort))
}
for _ in $(seq 240); do
  [[ -z "$(stale_taps)" ]] && break
  sleep 1
done
acc_expect "no TAP of the killed process's stock is left in the hub ($(grep -c . <<< "${taps_before}") TAPs stood)" \
  "" "$(stale_taps | tr '\n' ' ')"

# Killing one leaves the other.
expect_vmm_holds_its_queue "after the node restarted" "${first}" "${first_jail}"
succeeds "kill ${first}" tenant sandbox delete "${first}"
expect_bound "the killed guest's binding is gone and the other's stays" 1
[[ -n "${first_vmm}" ]] && await_exit "${first_vmm}"
# The slot's own copy of the TAP queue keeps the queue attached, so the VMM's exit moves the
# TAP's carrier nowhere. Only a TAP that stands can say so: a released slot goes back to a stock
# below its high watermark and is destroyed, its TAP with it, where the stock is full, as an idle
# stock whose low watermark is its high one (a lane's small stock) always is.
carrier_after="$(carrier_changes "${first_jail}")"
slot_low="$(acc_toml_get "${node_config}" pool.slot low_watermark 1024)"
slot_high="$(acc_toml_get "${node_config}" pool.slot high_watermark 2048)"
if [[ "${carrier_after}" == "?" && "${slot_low}" =~ ^[0-9]+$ && "${slot_high}" =~ ^[0-9]+$ ]] \
  && (( slot_low >= slot_high )) && ! tap_stands "${first_jail}"; then
  acc_note "not judged: the exit of ${first}'s VMM left its TAP's carrier as it was: the node's slot stock stands at its high watermark (${slot_high}), so the released slot was destroyed and no TAP ${first_jail} is left to read"
else
  acc_expect "the exit of ${first}'s VMM, which outlived the restart, left its TAP's carrier as it was" \
    "${first_carrier}" "${carrier_after}"
fi
egress "the second guest after the first was killed" "${second}"

# Ingress hot upgrade: the unit's main process hands its listeners to a successor.
net_main_pid() {
  systemctl show -p MainPID --value "$(cat "${ACC_RUN_DIR}/node-net.unit")" 2>/dev/null
}
# The unit's main process once it is no longer <pid>, within 20 s; nothing where it stays.
net_successor() { # <pid>
  local pid
  for _ in $(seq 100); do
    pid="$(net_main_pid)"
    if [[ -n "${pid}" && "${pid}" != 0 && "${pid}" != "$1" ]]; then
      echo "${pid}"
      return 0
    fi
    sleep 0.2
  done
  return 1
}
# The pid file names the process that serves, with its start time, as every pid record does.
record_net_pid() { # <pid>
  local stat
  stat="$(cat "/proc/$1/stat" 2>/dev/null)"
  printf '%s %s\n' "$1" "$(awk '{ print $20 }' <<< "${stat##*) }")" > "${ACC_RUN_DIR}/node-net.pid"
}
net_restarts() {
  systemctl show -p NRestarts --value "$(cat "${ACC_RUN_DIR}/node-net.unit")" 2>/dev/null
}
# The unit's watchdog period in whole seconds; 20, the shipped unit's, where it cannot be read.
net_watchdog_secs() {
  local period
  period="$(systemctl show -p WatchdogUSec --value "$(cat "${ACC_RUN_DIR}/node-net.unit")" 2>/dev/null)"
  if [[ "${period}" =~ ^([0-9]+)s$ ]]; then echo "${BASH_REMATCH[1]}"; else echo 20; fi
}
if (( ACC_NET_UNIT == 1 )); then
  net_unit="$(cat "${ACC_RUN_DIR}/node-net.unit")"
  old_pid="$(net_main_pid)"
  kill -USR2 "${old_pid}" 2>/dev/null
  if new_pid="$(net_successor "${old_pid}")"; then
    acc_pass "ingress hot upgrade changes the unit's main process"
    record_net_pid "${new_pid}"
  else
    acc_fail "ingress hot upgrade did not publish a successor"
  fi
  egress "after ingress hot upgrade" "${second}"
  old_gone=0
  for _ in $(seq 100); do
    if [[ ! -d "/proc/${old_pid}" ]]; then
      old_gone=1
      break
    fi
    sleep 0.2
  done
  if (( old_gone )); then
    acc_pass "old ingress exits within its finite drain"
  else
    acc_fail "old ingress outlived its finite drain"
  fi

  # A failed candidate must leave its parent live. The installed executable is replaced by
  # rename, never written in place: the serving process is executing the old inode.
  installed="/usr/local/libexec/accnet/${net_unit}/agentrund"
  serving="$(net_main_pid)"
  if mv "${installed}" "${installed}.saved"; then
    printf '#!/bin/sh\nexit 19\n' > "${installed}.candidate"
    chmod 0755 "${installed}.candidate"
    mv "${installed}.candidate" "${installed}"
    kill -USR2 "${serving}" 2>/dev/null
    sleep 3
    mv -f "${installed}.saved" "${installed}"
  else
    acc_fail "the installed network executable ${installed} could not be set aside"
  fi
  acc_expect "failed ingress candidate retains the serving process" "${serving}" "$(net_main_pid)"
  egress "after failed ingress hot upgrade" "${second}"
fi

# Continuity while control is down and ingress restarts: a detached program in the second guest
# keeps opening real DNS and TCP flows. Direct delivery to an interception listener is refused
# by design and cannot stand in for this path.
[[ "$(in_guest "${second}" python3 -c "${detach_program}" egress-continuity "${continuity_probe}" \
  "${allowed_name}" "${witness_v4}" "${witness_port}")" == started ]] \
  || acc_die "the guest continuity probe did not start"
continuity_started="$(date +%s)"
acc_stop_checked node
if (( ACC_NET_UNIT == 1 )); then
  # A candidate takes the routes from its predecessor, over the pair the two share, so the
  # handoff needs no control process: the candidate becomes the unit's main process, and the
  # control process states the node to it again at its next dial. The successor then feeds the
  # unit's watchdog itself: one that left it to its predecessor is aborted a period after the
  # predecessor's last feed, and the unit starts again.
  handoff_pid="$(net_main_pid)"
  restarts_before="$(net_restarts)"
  handoff_at="$(date +%s)"
  kill -USR2 "${handoff_pid}" 2>/dev/null
  if successor="$(net_successor "${handoff_pid}")"; then
    acc_pass "ingress hands off with no control process: the unit's main process changed"
    record_net_pid "${successor}"
  else
    acc_fail "ingress did not hand off with no control process"
    successor="${handoff_pid}"
  fi
  outlive=$(( handoff_at + $(net_watchdog_secs) + 3 - $(date +%s) ))
  (( outlive > 0 )) && sleep "${outlive}"
  acc_expect "the successor is still the unit's main process a watchdog period after the handoff" \
    "${successor}" "$(net_main_pid)"
  acc_expect "the service manager did not start the unit again meanwhile" "${restarts_before}" "$(net_restarts)"
else
  sleep 5
fi
acc_stop_checked node-net
# The old socket path can outlive its listener.
rm -f "${mount_dir}/run/net/net.sock"
acc_start_net node "${report_dir}/net.log" "${bin}/agentrund" "${node_config}"
acc_wait_net "${mount_dir}/run" node-net 60 \
  || acc_die "the network process did not serve without a control process: $(last_lines "${report_dir}/net.log")"
sleep 5
start_node || acc_die "the node did not listen after both its units restarted: $(last_lines "${report_dir}/node.log")"
expect_bound "the guest is still bound after both units restarted" 1
continuity_duration=$(( $(date +%s) - continuity_started ))
if in_guest "${second}" python3 -c "${collect_program}" egress-continuity > "${report_dir}/egress-continuity.jsonl"; then
  verdict="$(python3 -c "${continuity_verdict_program}" "${report_dir}/egress-continuity.jsonl" "${continuity_duration}")"
  if [[ "${verdict}" == ok ]]; then
    acc_pass "guest DNS and TCP continue while control is down and ingress restarts"
  else
    acc_fail "guest DNS and TCP continuity during management restart: ${verdict}"
  fi
else
  acc_fail "the guest continuity probe did not report"
fi
egress "after both units restarted" "${second}"

(( worker_probes )) && worker_lifecycle "${second}"
succeeds "kill ${second}" tenant sandbox delete "${second}"
(( worker_probes )) && worker_retirement
(( worker_resources )) && worker_resource_population
expect_bound "no binding is left once every guest is gone" 0

# Warm stock. Stock is not configuration and not a tenant call: an operator builds it through
# the node-control routes and hands it over with a take.
node_id="$(acc_toml_get "${node_config}" node node_id node1)"
model="$(create_guest)" || acc_die "a guest to read the stock's shape from did not boot"
acc_expect "the node answers the model guest's record" 200 \
  "$(node_call GET "/internal/v1/sandboxes/${model}?tenant_id=${tenant_name}" -)"
cp "${report_dir}/node-call.json" "${report_dir}/model-record.json"
succeeds "kill ${model}" tenant sandbox delete "${model}"
expect_bound "no binding is left once the model guest is gone" 0
# A create's request id is its placement operation, from which the sandbox id is derived, and
# the node refuses any other: five fresh UUIDv7s.
python3 -c "${warm_bodies_program}" "${report_dir}" "${node_id}" "${node_instance_uid}" "${tenant_name}" \
  "$(acc_uuid_v7)" "$(acc_uuid_v7)" "$(acc_uuid_v7)" "$(acc_uuid_v7)" "$(acc_uuid_v7)" \
  || acc_die "the warm stock's bodies could not be built from the model guest's record"
acc_expect "the stock is built" 201 "$(node_call POST /internal/v1/sandboxes "${report_dir}/warm-create-body.json")"
warm="$(acc_json "${report_dir}/node-call.json" sandbox sandbox_id 2>/dev/null)"
[[ "${warm}" =~ ^ar1- ]] || acc_die "building stock answered no sandbox: $(cat "${report_dir}/node-call.json")"
acc_pass "${warm} booted as stock"
acc_expect "it waits in the node's idle state" warm "$(acc_json "${report_dir}/node-call.json" sandbox state)"
expect_bound "the stock is bound to its create's policy" 1
expect_settled "the stock is admitted to nothing: no mark is open on the host" 0 open_marks
expect_settled "and the hub lets it nowhere" 0 open_jail_gates
acc_expect "the stock is not in the tenant's list" no "$(listed "${warm}")"
takes_series='agentrun_operation_duration_seconds_count{operation="warm_take"}'
takes="$(metric_value "${takes_series}")"
takes="${takes%%.*}"
acc_expect "a take hands the stock over" 200 "$(node_call POST /internal/v1/warm:take "${report_dir}/warm-take-1-body.json")"
acc_expect "and it is a take" taken "$(acc_json "${report_dir}/node-call.json" outcome)"
acc_expect "of the sandbox built for the key" "${warm}" "$(acc_json "${report_dir}/node-call.json" sandbox sandbox_id)"
acc_expect "now running" running "$(acc_json "${report_dir}/node-call.json" sandbox state)"
takes_now="$(metric_value "${takes_series}")"
acc_expect "the node counted the take" "$(( ${takes:-0} + 1 ))" "${takes_now%%.*}"
expect_bound "the take bound the guest in the node's table" 1
expect_settled "the take opened the guest's mark on the host" 1 open_marks
expect_settled "and the hub lets it through" 1 open_jail_gates
node_call POST /internal/v1/warm:take "${report_dir}/warm-take-1-body.json" > /dev/null
acc_expect "the same take, repeated, answers the sandbox it took" "${warm}" \
  "$(acc_json "${report_dir}/node-call.json" sandbox sandbox_id)"
node_call POST /internal/v1/warm:take "${report_dir}/warm-take-2-body.json" > /dev/null
acc_expect "another take finds no stock" no_warm "$(acc_json "${report_dir}/node-call.json" outcome)"
acc_expect "what was taken is in the tenant's list" yes "$(listed "${warm}")"
egress "from taken stock" "${warm}"
succeeds "kill ${warm}" tenant sandbox delete "${warm}"
expect_bound "no binding is left once the taken guest is gone" 0

# A live policy update, its replay and a control restart.
policy_guest="$(create_guest)" || acc_die "the live policy guest did not boot"
egress "before live policy update" "${policy_guest}"
for mode in none unrestricted; do
  printf '{"allow":{"mode":"%s"},"deny":[]}\n' "${mode}" > "${report_dir}/live-${mode}.json"
  "${bin}/agentrun" --output json policy compile "${report_dir}/live-${mode}.json" \
    > "${report_dir}/compiled-${mode}.json" || acc_die "live policy compilation failed"
done
live_update none
acc_expect "the identical update replays" 200 \
  "$(node_call PUT "/internal/v1/sandboxes/${policy_guest}/network-policy" "${report_dir}/live-update.json")"
acc_expect "replay preserves the active revision" \
  "$(acc_json "${report_dir}/live-none-status.json" active_revision)" \
  "$(acc_json "${report_dir}/node-call.json" active_revision)"
live_refused "the updated guest cannot resolve the allowed name"
acc_stop_checked node
start_node || acc_die "control did not restart after live policy update"
live_refused "the updated policy survives a control restart"
live_update unrestricted
egress "after restoring access with a new revision" "${policy_guest}"

# A start under a changed deny file. A process reads the file once, at its start, and an egress
# worker is a process of a version that names the file's contents: the running guest's
# execution stays in the group that serves it, so the guest keeps its binding revision and the
# reach its worker gives it, while the kernel's rules, which the control process writes again
# at its start, hold the new file for it at once. A guest created once a group of the new
# contents takes executions is refused the address the file names. A later start under the old
# file gives the running guest its whole reach back.
revision_before="$(binding_revision)"
[[ "${revision_before}" =~ ^[0-9]+$ ]] || acc_die "the live policy guest's binding revision could not be read"
versions_before="$(worker_versions)"
cp "${config}/deny.always" "${config}/deny.always.before"
echo "${witness_v4}/32" >> "${config}/deny.always"
acc_stop_checked node
start_node || acc_die "the node did not listen under a changed deny file: $(last_lines "${report_dir}/node.log")"
acc_expect "a start under a tightened deny file leaves the running guest's binding revision" \
  "${revision_before}" "$(binding_revision)"
witness_kept_v4 "the running guest under the tightened deny file" "${policy_guest}"
await_worker_version "$(( versions_before + 1 ))" "the tightened deny file"
tight_guest="$(create_guest)" || acc_die "a create under the tightened deny file was refused"
witness_denied_v4 "a guest created under the tightened deny file" "${tight_guest}"
live_update none
live_refused "an update of the running guest under the tightened deny file takes effect"
live_update unrestricted
witness_kept_v4 "the running guest under the tightened deny file, after two updates" "${policy_guest}"
succeeds "kill ${tight_guest}" tenant sandbox delete "${tight_guest}"
cp "${config}/deny.always.before" "${config}/deny.always"
acc_stop_checked node
start_node || acc_die "the node did not listen once the deny file was restored: $(last_lines "${report_dir}/node.log")"
await_worker_version "$(( versions_before + 2 ))" "the restored deny file"
egress "once the deny file was restored" "${policy_guest}"
succeeds "kill the live policy guest" tenant sandbox delete "${policy_guest}"
expect_bound "no live update binding remains" 0

# What a create and a kill cost: notes, not judged.
timings > "${report_dir}/timings-before.txt"
list_ns=0
create_ns=0
kill_ns=0
for _ in $(seq 40); do
  t0="$(date +%s%N)"
  tenant sandbox list >> "${report_dir}/cli.log" 2>&1
  t1="$(date +%s%N)"
  id="$(create_guest)" || acc_die "a create in the cost population was refused"
  t2="$(date +%s%N)"
  succeeds "kill ${id}" tenant sandbox delete "${id}"
  t3="$(date +%s%N)"
  list_ns=$(( list_ns + t1 - t0 ))
  create_ns=$(( create_ns + t2 - t1 ))
  kill_ns=$(( kill_ns + t3 - t2 ))
done
timings > "${report_dir}/timings-after.txt"
acc_note "forty creates took $(( create_ns / 1000000 )) ms and forty kills $(( kill_ns / 1000000 )) ms, as the command line saw them"
acc_note "forty read-only requests (sandbox list), made the same way, took $(( list_ns / 1000000 )) ms: what the command line and the request cost with no work done"
server_creates="$(timing_summary "${report_dir}/timings-before.txt" "${report_dir}/timings-after.txt" | grep -F 'operation="vmm_create"')"
if [[ "${server_creates}" =~ :\ ([0-9]+)\ samples ]] && (( BASH_REMATCH[1] >= 40 )); then
  acc_pass "the node timed the population's creates itself: ${server_creates#timing }"
else
  acc_fail "the node timed ${server_creates:-no create} of the population's forty"
fi
note_lines "$(timing_summary "${report_dir}/timings-before.txt" "${report_dir}/timings-after.txt")"

# Concurrent creates and kills.
concurrent_worker() { # <worker>
  local worker="$1" round id
  for round in 1 2 3 4 5 6; do
    if id="$(create_guest)"; then
      if tenant sandbox delete "${id}" >> "${report_dir}/cli.log" 2>&1; then
        echo "ok ${id}" >> "${report_dir}/concurrent.txt"
      else
        echo "kill-failed ${worker} ${id}" >> "${report_dir}/concurrent.txt"
      fi
    else
      echo "create-failed ${worker} round ${round}" >> "${report_dir}/concurrent.txt"
    fi
  done
}
: > "${report_dir}/concurrent.txt"
concurrent_started="$(date +%s%N)"
concurrent_pids=()
for worker in 1 2 3 4 5 6 7 8; do
  concurrent_worker "${worker}" &
  concurrent_pids+=($!)
done
# Waited for by pid: the node's processes are children of this shell too.
for pid in "${concurrent_pids[@]}"; do
  wait "${pid}"
done
acc_note "forty-eight concurrent create-and-kill rounds took $(( ($(date +%s%N) - concurrent_started) / 1000000 )) ms"
acc_expect "every concurrent create and kill succeeded" 48 "$(grep -c '^ok ' "${report_dir}/concurrent.txt")"
note_lines "$(grep -v '^ok ' "${report_dir}/concurrent.txt" | head -5)"
expect_bound "no binding is left after the concurrent rounds" 0
for _ in $(seq 40); do
  [[ "$(open_marks)" == 0 && "$(open_jail_gates)" == 0 ]] && break
  sleep 0.5
done
acc_expect "no mark is open on the host after the concurrent rounds" 0 "$(open_marks)"
acc_expect "the hub lets no guest through after the concurrent rounds" 0 "$(open_jail_gates)"
acc_expect "no admission record is left once every guest is gone" 0 "$(admission_rows)"

# What a restore costs: notes.
restore_id="$(create_guest)" || acc_die "a guest for the restore population did not boot"
timings > "${report_dir}/timings-restore-before.txt"
pause_ns=0
resume_ns=0
for _ in $(seq 10); do
  t0="$(date +%s%N)"
  tenant sandbox pause "${restore_id}" >> "${report_dir}/cli.log" 2>&1 || acc_fail "pause ${restore_id} failed"
  t1="$(date +%s%N)"
  tenant sandbox resume "${restore_id}" >> "${report_dir}/cli.log" 2>&1 || acc_fail "resume ${restore_id} failed"
  t2="$(date +%s%N)"
  pause_ns=$(( pause_ns + t1 - t0 ))
  resume_ns=$(( resume_ns + t2 - t1 ))
done
timings > "${report_dir}/timings-restore-after.txt"
acc_note "ten pauses took $(( pause_ns / 1000000 )) ms and ten resumes $(( resume_ns / 1000000 )) ms, as the command line saw them"
acc_note "the node's own account of the ten pauses and ten resumes:"
note_lines "$(timing_summary "${report_dir}/timings-restore-before.txt" "${report_dir}/timings-restore-after.txt")"
succeeds "kill ${restore_id}" tenant sandbox delete "${restore_id}"

if (( kvm_acceptance )); then
  acc_note "running full KVM acceptance on this run's node and slot"
  env -u AGENTRUN_RUNTIME_ENV \
    AGENTRUN_FIRECRACKER="${firecracker}" AGENTRUN_KERNEL="${kernel}" \
    AGENTRUN_TOOLS="${tools}" \
    AGENTRUN_CONFIG="${node_config}" AGENTRUN_ROOTFS="${mount_dir}/rootfs.ext4" \
    AGENTRUN_ADMIN_TOKEN_FILE="${secrets}/admin-token" \
    AGENTRUN_TENANT_TOKEN_FILE="${secrets}/tenant-token" \
    AGENTRUN_CONTROL_TOKEN_FILE="${secrets}/control-token" \
    AGENTRUN_ENDPOINT="${endpoint}" AGENTRUN_TEMPLATE=acceptance \
    AGENTRUN_DATA_DIR="${mount_dir}/node" AGENTRUN_ARTIFACT_ROOT="${mount_dir}/artifacts" \
    AGENTRUN_ACCEPTANCE_DIR="${report_dir}/kvm" \
    scripts/linux-kvm-acceptance.sh > "${report_dir}/kvm.log" 2>&1 \
    || acc_fail "full KVM acceptance failed; see ${report_dir}/kvm.log"
fi

acc_alone "at end"
