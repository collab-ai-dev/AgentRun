#!/usr/bin/env bash
# Two uses of one file.
#
# Sourced (by scripts/acceptance-lib.sh and by each drill): the variables and defaults every drill
# derives from: where the binaries and the kit are, the ports a drill starts from, the tenant, and
# the guest network profile. It only assigns values a caller has not set, so an exported value or
# a machine profile (.env, see .env.example) always wins. Sourcing makes no directory, starts no
# process and changes nothing on the host.
#
# A value whose presence is a choice is never defaulted here: a node already running (its file,
# endpoint, directories and credentials), the Cloud Hypervisor pair, the busybox a tools drive is
# built with, and the probe endpoints and resolver a guest is checked against. Only the caller or
# the machine profile names one, and a caller that sets one empty keeps it empty (the profile
# never fills a value that is set), so a runner's "none" reaches every drill it starts, though
# each drill sources this file again. The kit's Firecracker pair, tools drive and root image are
# defaulted only where the kit holds them.
#
# Run: prepares a single-node acceptance environment and prints the exports the authoritative
# acceptance scripts expect (linux-kvm-acceptance.sh and the drills that measure a running node):
#
#   eval "$(sudo scripts/acceptance-env.sh --data-dir DIR --base-rootfs IMAGE --busybox BIN \
#             --probe-v4 ADDR:PORT --probe-v6 [ADDR]:PORT --dns-resolver ADDR:PORT ...)"
#
# Those scripts do not own configuration, credentials or images: they assume a production node is
# already running. Standing that node up by hand is where the sharp edges live, so they are
# encoded here instead of rediscovered:
#
#   * artifact_storage.root is under the data directory, on its filesystem: a VM's hold hard-links
#     its files, so it shares a filesystem with the system directory. Reflink is an optional copy
#     optimization.
#   * Every guest boots from a tools drive holding its init, the agent and a static busybox; the
#     template is the base image as it is, carrying no agent. The drive is built here from the
#     busybox given (scripts/guest/build-tools-drive.sh), with its attestation beside it, and the
#     backend's boot arguments name no init: the driver adds the drive's.
#   * Firecracker and its kernel are the published pair of this tree's sources
#     (scripts/prepare-agentrun-runtime.sh), checked by digest; a host-installed binary is never
#     substituted.
#   * The example node file ships public placeholder probe endpoints and a public DNS resolver.
#     Controlled dual-stack endpoints and a resolver must be supplied, or every create is refused
#     with 503.
#   * The example's native network plane names a policy store under /etc and a dual-stack guest
#     profile, and a node does not start without the store or without forwarding for every family
#     its profile turns on. A scratch host has no such store, so the node gets the plane every
#     drill's node gets: a store beside the node file and the profile AGENTRUN_NATIVE_PROFILE
#     names, dual-stack unless it names ipv4-only or ipv6-only. A dual-stack or IPv6-only node
#     needs the host to forward IPv6.
#   * A standalone create that names no network runs under the node's default network: native,
#     with no restriction beyond the platform's denies.
#
# The run writes the node file, its credentials and the tools drive, checks the file with
# `agentrund --check`, and prints on standard output only `export` lines and, as comments, the
# commands that start the node's three processes; what it did goes to standard error. Exit 0, 1
# when a step failed (no exports then), 2 on a usage error. It builds a development/acceptance
# node; it is not a production installer.

export LC_ALL=C

ACC_ENV_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
: "${ACC_TREE:=$(cd "${ACC_ENV_DIR}/.." && pwd)}"

# A machine profile, where one is named or the tree holds one: `KEY=value` lines as
# scripts/agentrun-env.sh checks them. Values already exported are kept.
_acc_env_profile() {
  local file="$1" line key value
  [[ -f "${file}" ]] || return 0
  while IFS= read -r line || [[ -n "${line}" ]]; do
    [[ "${line}" =~ ^[[:space:]]*(#|$) ]] && continue
    [[ "${line}" =~ ^[[:space:]]*(export[[:space:]]+)?([A-Z][A-Z0-9_]*)=(.*)$ ]] || continue
    key="${BASH_REMATCH[2]}"
    value="${BASH_REMATCH[3]}"
    [[ -n "${!key+set}" ]] && continue
    # A value written with `printf %q` reads back through eval of its quoting only, or, where it
    # is one bare word such as \[2001:db8::1\]:443, without its backslashes.
    if [[ "${value}" =~ ^[\'\"$] ]]; then
      eval "value=${value}"
    elif [[ "${value}" == *\\* ]]; then
      # shellcheck disable=SC2162  # taking the backslashes is the point
      IFS= read value <<< "${value}"
    fi
    printf -v "${key}" '%s' "${value}"
    export "${key?}"
  done < "${file}"
}
_acc_env_profile "${AGENTRUN_ENV_FILE:-${ACC_TREE}/.env}"
unset -f _acc_env_profile

# ----------------------------------------------------------------------------------------------
# The binaries this tree builds.

: "${AGENTRUN_PROFILE:=release}"
: "${AGENTRUN_TARGET_DIR:=${CARGO_TARGET_DIR:-${ACC_TREE}/target}}"
: "${AGENTRUN_BIN:=${AGENTRUN_TARGET_DIR}/${AGENTRUN_PROFILE}}"
: "${AGENTRUN_AGENTRUND:=${AGENTRUN_BIN}/agentrund}"
: "${AGENTRUN_CLI:=${AGENTRUN_BIN}/agentrun}"
: "${AGENTRUN_API_SERVER:=${AGENTRUN_BIN}/agentrun-api-server}"
: "${AGENTRUN_ADMIN:=${AGENTRUN_BIN}/agentrun-admin}"
: "${AGENTRUN_STORE:=${AGENTRUN_BIN}/agentrun-store}"
: "${AGENTRUN_INGRESS:=${AGENTRUN_BIN}/agentrun-ingress}"
: "${AGENTRUN_COLLECTOR:=${AGENTRUN_BIN}/agentrun-collector}"
: "${AGENTRUN_REMOTE_IMAGE:=${AGENTRUN_BIN}/agentrun-remote-image}"
: "${AGENTRUN_OCI_TEMPLATE:=${AGENTRUN_BIN}/agentrun-oci-template}"
: "${AGENTRUN_BENCH:=${AGENTRUN_BIN}/agentrun-bench}"
: "${AGENTRUN_BENCH_GUEST:=${AGENTRUN_BIN}/agentrun-bench-guest}"
: "${AGENTRUN_BENCH_ORIGIN:=${AGENTRUN_BIN}/agentrun-bench-origin-restore}"
: "${AGENTRUN_ACCEPTANCE_BIN:=${AGENTRUN_BIN}}"

# ----------------------------------------------------------------------------------------------
# The kit: the VMM and kernel pair, the tools drive and the root image. A runtime profile
# (scripts/prepare-agentrun-runtime.sh) names an immutable pair; acc_require_agentrun_runtime
# checks it against this tree before a drill uses it. A kit path is a default only where the kit
# holds that file, so a host without the kit gets each drill's own "required" refusal rather
# than a path that does not exist. The Cloud Hypervisor pair (AGENTRUN_CLOUD_HYPERVISOR,
# AGENTRUN_CLOUD_HYPERVISOR_KERNEL) and the busybox (AGENTRUN_BUSYBOX) have no default: naming
# one chooses a drill's variant, or a tools drive built from this tree, over the build a runner
# makes when it is absent.

: "${AGENTRUN_KIT:=/opt/agentrun}"
_acc_env_kit() { # <key> <path>: <key> names <path> where the caller left it empty and the kit holds it
  [[ -z "${!1:-}" && -e "$2" ]] || return 0
  printf -v "$1" '%s' "$2"
  export "${1?}"
}
_acc_env_kit AGENTRUN_FIRECRACKER "${AGENTRUN_KIT}/bin/firecracker"
_acc_env_kit AGENTRUN_KERNEL "${AGENTRUN_KIT}/kernels/vmlinux"
_acc_env_kit AGENTRUN_TOOLS "${AGENTRUN_KIT}/tools.img"
_acc_env_kit AGENTRUN_ROOTFS "${AGENTRUN_KIT}/rootfs.ext4"
unset -f _acc_env_kit
: "${AGENTRUN_RUNTIME_DIR:=${AGENTRUN_KIT}/runtime}"

# ----------------------------------------------------------------------------------------------
# A node already running on the host, for the drills that measure one rather than start their
# own: AGENTRUN_CONFIG, AGENTRUN_ENDPOINT, AGENTRUN_DATA_DIR, AGENTRUN_ARTIFACT_ROOT and the token
# files AGENTRUN_ADMIN_TOKEN_FILE, AGENTRUN_CONTROL_TOKEN_FILE, AGENTRUN_TENANT_TOKEN_FILE. None
# is defaulted: a drill measures a running node only where its caller names one. The template a
# node holds is named here, since a drill's own node holds it under the same name.

: "${AGENTRUN_TEMPLATE:=acceptance}"

# ----------------------------------------------------------------------------------------------
# The run: the tenant every drill's sandboxes belong to, where a run writes. The reachability a
# guest is checked against (AGENTRUN_PROBE_V4, AGENTRUN_PROBE_V6, AGENTRUN_DNS_RESOLVER, each
# ADDR:PORT) is the host's own controlled endpoints and has no default.

: "${AGENTRUN_TENANT:=accept01}"
: "${ACC_OVERLAY_TENANT:=${AGENTRUN_TENANT}}"
: "${AGENTRUN_REPORTS:=${ACC_TREE}/target/acceptance-reports}"
: "${AGENTRUN_SCRATCH:=/var/tmp/agentrun-acceptance}"
: "${AGENTRUN_ALLOWED_NAME:=example.com}"

# The guest network profile a drill runs: the deployment's default, dual-stack, unless
# AGENTRUN_NATIVE_PROFILE names another (acc_native_profile reads it).
: "${AGENTRUN_NATIVE_PROFILE:=dual-stack}"

# Drills run on a shared host. Only a run that holds it alone may decide against a stored
# baseline, and only such a run removes nothing it did not make (it never does).
: "${AGENTRUN_EXCLUSIVE_HOST:=0}"

export AGENTRUN_PROFILE AGENTRUN_TARGET_DIR AGENTRUN_BIN AGENTRUN_AGENTRUND AGENTRUN_CLI \
  AGENTRUN_API_SERVER AGENTRUN_ADMIN AGENTRUN_STORE AGENTRUN_INGRESS AGENTRUN_COLLECTOR \
  AGENTRUN_REMOTE_IMAGE AGENTRUN_OCI_TEMPLATE AGENTRUN_BENCH AGENTRUN_BENCH_GUEST AGENTRUN_BENCH_ORIGIN \
  AGENTRUN_ACCEPTANCE_BIN AGENTRUN_KIT AGENTRUN_RUNTIME_DIR AGENTRUN_TEMPLATE AGENTRUN_TENANT \
  ACC_OVERLAY_TENANT AGENTRUN_REPORTS AGENTRUN_SCRATCH AGENTRUN_ALLOWED_NAME AGENTRUN_NATIVE_PROFILE \
  AGENTRUN_EXCLUSIVE_HOST

# ----------------------------------------------------------------------------------------------
# Run rather than sourced: the node preparer. The library sources this file again; that pass only
# assigns.

if [[ "${BASH_SOURCE[0]}" != "${0}" || -n "${_ACC_ENV_PREPARER:-}" ]]; then
  return 0
fi
_ACC_ENV_PREPARER=1
set -uo pipefail
cd "${ACC_TREE}" || exit 2
# shellcheck source=acceptance-lib.sh
source scripts/acceptance-lib.sh

_acc_env_usage() {
  cat >&2 <<'USAGE'
usage: scripts/acceptance-env.sh --data-dir DIR --base-rootfs IMAGE [--firecracker BINARY]
                                 [--kernel VMLINUX] --busybox BIN [--bwrap BIN]
                                 --probe-v4 ADDR:PORT --probe-v6 [ADDR]:PORT
                                 --dns-resolver ADDR:PORT
                                 [--config-dir DIR] [--run-dir DIR] [--port PORT] [--pool-size SIZE]

  --data-dir     writable directory: node.system_dir, and artifact_storage.root under it
  --base-rootfs  template image: a plain filesystem image, which carries no agent
  --firecracker  the published binary of this tree's source; defaults from AGENTRUN_FIRECRACKER
  --kernel       the published 6.18 guest kernel (scripts/guest/build-kernel.sh); defaults from
                 AGENTRUN_KERNEL
  --busybox      static busybox for the tools drive (scripts/guest/build-tools-drive.sh)
  --bwrap        static bwrap for the tools drive (scripts/guest/build-bubblewrap.sh); without it
                 build-bubblewrap.sh builds one, which fetches the pinned bubblewrap release
  --probe-v4/6   reachable TCP endpoints for the network capability probes, as addresses
  --dns-resolver controlled resolver reachable over both UDP and TCP
  --config-dir   where the node file and credentials are written (default /etc/agentrun-acceptance)
  --run-dir      node.run_dir (default DATA_DIR-run): a node's own, never the host's /run/agentrun,
                 which another node on a shared host may be using
  --port         control API port (default 2668, a thousand higher a slot); the ingress listens on
                 the next port
  --pool-size    warm sandboxes the authoritative warm population keeps ready (default 4)
USAGE
  exit 2
}

data_dir=""
base_rootfs=""
firecracker="${AGENTRUN_FIRECRACKER:-}"
kernel="${AGENTRUN_KERNEL:-}"
busybox=""
bwrap=""
probe_v4=""
probe_v6=""
dns_resolver=""
config_dir=/etc/agentrun-acceptance
run_dir=""
port=""
pool_size=4
while (( $# > 0 )); do
  case "$1" in
    --data-dir) data_dir="${2:-}"; shift 2 || _acc_env_usage ;;
    --base-rootfs) base_rootfs="${2:-}"; shift 2 || _acc_env_usage ;;
    --firecracker) firecracker="${2:-}"; shift 2 || _acc_env_usage ;;
    --kernel) kernel="${2:-}"; shift 2 || _acc_env_usage ;;
    --busybox) busybox="${2:-}"; shift 2 || _acc_env_usage ;;
    --bwrap) bwrap="${2:-}"; shift 2 || _acc_env_usage ;;
    --probe-v4) probe_v4="${2:-}"; shift 2 || _acc_env_usage ;;
    --probe-v6) probe_v6="${2:-}"; shift 2 || _acc_env_usage ;;
    --dns-resolver) dns_resolver="${2:-}"; shift 2 || _acc_env_usage ;;
    --config-dir) config_dir="${2:-}"; shift 2 || _acc_env_usage ;;
    --run-dir) run_dir="${2:-}"; shift 2 || _acc_env_usage ;;
    --port) port="${2:-}"; shift 2 || _acc_env_usage ;;
    --pool-size) pool_size="${2:-}"; shift 2 || _acc_env_usage ;;
    -h | --help) _acc_env_usage ;;
    *) echo "acceptance-env.sh: unknown argument: $1" >&2; _acc_env_usage ;;
  esac
done
[[ -n "${data_dir}" && -n "${base_rootfs}" && -n "${busybox}" ]] || _acc_env_usage
[[ -n "${probe_v4}" && -n "${probe_v6}" && -n "${dns_resolver}" ]] || _acc_env_usage
[[ -z "${port}" || "${port}" =~ ^[1-9][0-9]*$ ]] || _acc_env_usage
[[ "${pool_size}" =~ ^[0-9]+$ ]] || _acc_env_usage

# Everything the preparation says goes to standard error; standard output is the exports alone.
{
  bin="${AGENTRUN_ACCEPTANCE_BIN}"
  acc_require_host python3 openssl curl ss ip nft
  acc_require_file --base-rootfs "${base_rootfs}"
  acc_require_file --busybox "${busybox}"
  [[ -z "${bwrap}" ]] || acc_require_file --bwrap "${bwrap}"
  acc_require_agentrun_runtime "${firecracker}" "${kernel}"
  firecracker="${ACC_FIRECRACKER}"
  kernel="${ACC_KERNEL}"
  [[ -x "${bin}/agentrund" ]] || acc_die "${bin}/agentrund is not built: cargo build --release -p agentrun-daemon -p agentrun-image-tools"
  for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
    acc_reachable "${target}" || acc_die "${target} is not reachable; every create would be refused"
  done

  # The node's plane: the claim ends with this run, and the node started from the file then holds
  # the plane by its own names, which a later claim sees.
  acc_slot_claim 1
  [[ -n "${port}" ]] || port="$(acc_slot_port 2668)"
  (( port + 1 < 65536 )) || acc_die "--port ${port} leaves no port for the ingress"
  for p in "${port}" $(( port + 1 )); do
    acc_port_free "${p}" || acc_die "port ${p} is in use; choose another --port"
  done

  data_dir="$(realpath -m "${data_dir}")"
  artifacts="${data_dir}/artifacts"
  [[ -n "${run_dir}" ]] || run_dir="${data_dir}-run"
  run_dir="$(realpath -m "${run_dir}")"
  config_dir="$(realpath -m "${config_dir}")"
  secrets="${config_dir}/secrets"
  ACC_DATA_TAIL="$(basename "${data_dir}")" acc_require_socket_fit "$(dirname "${data_dir}")"
  mkdir -p "${data_dir}" "${artifacts}" "${run_dir}" "${secrets}" \
    || acc_die "cannot make ${data_dir}, ${run_dir} or ${secrets}"
  chmod 0700 "${secrets}"
  # Every VMM's account passes through the data directory to its run directory.
  chmod 0711 "${data_dir}"

  # The tools drive, with its attestation beside it, read-only.
  tools="${data_dir}/tools/tools.erofs"
  mkdir -p "$(dirname "${tools}")"
  tool_args=(--busybox "$(realpath "${busybox}")")
  [[ -z "${bwrap}" ]] || tool_args+=(--bwrap "$(realpath "${bwrap}")")
  rm -f "${tools}" "${tools}.manifest"
  scripts/guest/build-tools-drive.sh --arch "$(uname -m)" --out "${tools}" "${tool_args[@]}" \
    > "${config_dir}/tools-drive.log" 2>&1 \
    || acc_die "the tools drive was not built: $(tail -3 "${config_dir}/tools-drive.log" | paste -sd ' ' -)"
  [[ -f "${tools}.manifest" ]] || acc_die "the tools drive ${tools} has no attestation beside it"
  chmod 0444 "${tools}" "${tools}.manifest"
  acc_pass "the tools drive ${tools}"

  # The template's image, as it is.
  rootfs="${data_dir}/rootfs.ext4"
  rm -f "${rootfs}"
  cp --reflink=auto "${base_rootfs}" "${rootfs}" && chmod 0444 "${rootfs}" \
    || acc_die "cannot copy --base-rootfs to ${rootfs}"

  # The credentials, kept across runs so a node already started from them keeps its clients.
  for name in admin-token control-token tenant-token ingress-forwarding-key; do
    [[ -s "${secrets}/${name}" ]] || acc_secret "${secrets}/${name}"
  done
  cp deploy/deny.always.example "${config_dir}/deny.always" || acc_die "cannot copy the deny list"

  # The node file: the shipped example, production configuration, with only what this host and
  # this node must name edited in.
  node_config="${config_dir}/node.toml"
  cp deploy/agentrund.example.toml "${node_config}" || acc_die "cannot write ${node_config}"
  acc_node_dirs "${node_config}" "${data_dir}"
  acc_toml_set "${node_config}" node run_dir "\"${run_dir}\""
  acc_toml_set "${node_config}" api listen "\"127.0.0.1:${port}\""
  acc_toml_set "${node_config}" vmm.firecracker binary "\"$(readlink -f "${firecracker}")\""
  acc_toml_set "${node_config}" vmm.firecracker kernel "\"$(readlink -f "${kernel}")\""
  acc_toml_set "${node_config}" vmm tools_drive "\"${tools}\""
  acc_toml_set "${node_config}" artifact_storage root "\"${artifacts}\""
  acc_toml_drop "${node_config}" template.artifacts
  acc_toml_set "${node_config}" network deny_always_file "\"${config_dir}/deny.always\""
  acc_toml_set "${node_config}" network.ingress listen "\"127.0.0.1:$(( port + 1 ))\""
  acc_toml_set "${node_config}" network.ingress advertise "\"127.0.0.1:$(( port + 1 ))\""
  acc_toml_set "${node_config}" network.ingress forwarded_metadata_key_file "\"${secrets}/ingress-forwarding-key\""
  acc_toml_set "${node_config}" network.native dns_resolver "\"${dns_resolver}\""
  acc_native_plane "${node_config}"
  acc_slot_node "${node_config}" node1
  acc_net_unit_prepare "${node_config}"
  acc_toml_set "${node_config}" network.probes ipv4_endpoint "\"${probe_v4}\""
  acc_toml_set "${node_config}" network.probes ipv6_endpoint "\"${probe_v6}\""
  acc_toml_set "${node_config}" auth admin_token_file "\"${secrets}/admin-token\""
  acc_toml_set "${node_config}" auth control_token_file "\"${secrets}/control-token\""
  acc_ticket_keys "${node_config}" "${secrets}"
  acc_toml_drop "${node_config}" auth.tenants
  cat >> "${node_config}" <<TOML

[[auth.tenants]]
name = "${AGENTRUN_TENANT}"
token_file = "${secrets}/tenant-token"

[network.default_policy]
deny = []

[network.default_policy.allow]
mode = "unrestricted"
TOML
  acc_overlay_template "${node_config}" "${AGENTRUN_TEMPLATE}" "${rootfs}" "${data_dir}" "${bin}" \
    || acc_die "the template ${AGENTRUN_TEMPLATE} could not be made from ${rootfs}"
  acc_toml_valid "${node_config}" || acc_die "the node file ${node_config} does not parse"
  "${bin}/agentrund" --config "${node_config}" --check > "${config_dir}/check.log" 2>&1 \
    || acc_die "agentrund refuses the node file: $(tail -2 "${config_dir}/check.log" | paste -sd ' ' -)"
  acc_pass "the node file ${node_config}"
  net_uid="$(acc_toml_get "${node_config}" network.native net_uid 0)"
} >&2

acc_result "the node file" >&2 || exit 1

_acc_env_export() { printf 'export %s=%q\n' "$1" "$2"; }
_acc_env_export AGENTRUN_CONFIG "${node_config}"
_acc_env_export AGENTRUN_ENDPOINT "http://127.0.0.1:${port}"
_acc_env_export AGENTRUN_ADMIN_TOKEN_FILE "${secrets}/admin-token"
_acc_env_export AGENTRUN_TENANT_TOKEN_FILE "${secrets}/tenant-token"
_acc_env_export AGENTRUN_CONTROL_TOKEN_FILE "${secrets}/control-token"
_acc_env_export AGENTRUN_DATA_DIR "${data_dir}"
_acc_env_export AGENTRUN_ARTIFACT_ROOT "${artifacts}"
_acc_env_export AGENTRUN_FIRECRACKER "${firecracker}"
_acc_env_export AGENTRUN_KERNEL "${kernel}"
_acc_env_export AGENTRUN_TOOLS "${tools}"
_acc_env_export AGENTRUN_ROOTFS "${rootfs}"
_acc_env_export AGENTRUN_BUSYBOX "$(realpath "${busybox}")"
_acc_env_export AGENTRUN_TEMPLATE "${AGENTRUN_TEMPLATE}"
_acc_env_export AGENTRUN_TEMPLATE_MANIFEST "${ACC_OVERLAY_MANIFEST:-}"
_acc_env_export AGENTRUN_TENANT "${AGENTRUN_TENANT}"
_acc_env_export AGENTRUN_POOL_SIZE "${pool_size}"
_acc_env_export AGENTRUN_PROBE_V4 "${probe_v4}"
_acc_env_export AGENTRUN_PROBE_V6 "${probe_v6}"
_acc_env_export AGENTRUN_DNS_RESOLVER "${dns_resolver}"
_acc_env_export AGENTRUN_ACCEPTANCE_BIN "${bin}"
net_prefix=""
if [[ "${net_uid}" =~ ^[0-9]+$ ]] && (( net_uid != 0 )); then
  net_prefix="setpriv --reuid ${net_uid} --regid ${net_uid} --clear-groups --inh-caps +net_bind_service,+dac_override --ambient-caps +net_bind_service,+dac_override "
fi
cat <<START
# Start the node's three processes as root, as its units run them (deploy/systemd), each in its
# own session, then run the drills against it:
#   ${bin}/agentrund remote --config ${node_config}
#   install -d -o ${net_uid} -g ${net_uid} -m 0700 ${run_dir}/net
#   ${net_prefix}${bin}/agentrund net --config ${node_config}
#   ${bin}/agentrund --config ${node_config}
START
