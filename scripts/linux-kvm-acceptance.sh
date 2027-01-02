#!/usr/bin/env bash
# The authoritative single-node populations on Linux/KVM: the node lifecycle levels of
# agentrun-bench (template boot, startup-snapshot restore, warm take, exec round trip), each
# asserting where it was served from, against a node in production configuration that holds the
# overlay template `acceptance` and gives every create the default network.
#
# usage: scripts/linux-kvm-acceptance.sh [--image FILE --mount DIR] [--report-dir DIR]
#          [--firecracker BINARY] [--kernel VMLINUX] [--tools IMAGE] [--rootfs IMAGE]
#          [--probe-v4 HOST:PORT] [--probe-v6 [ADDR]:PORT] [--dns-resolver ADDR:PORT]
#          [--cloud-hypervisor BINARY --cloud-hypervisor-kernel BZIMAGE]
#          [--size SIZE] [--port-base PORT] [--no-build] [--prepare-host]
#
# Two ways to run it:
#   - against a node already running, when the caller names one: AGENTRUN_CONFIG (not empty)
#     names its node file, AGENTRUN_ENDPOINT reaches it and AGENTRUN_ADMIN_TOKEN_FILE,
#     AGENTRUN_TENANT_TOKEN_FILE and AGENTRUN_CONTROL_TOKEN_FILE are its credentials. The file must
#     name the exact immutable pair checked here, and exactly one running agentrund must have
#     started from it since it last changed; the backend it runs is the one its file names. This
#     is how a drill hands its own node over, and how a deployed node is measured:
#     `eval "$(sudo scripts/acceptance-env.sh ...)"` prepares that node and prints these exports
#     (AGENTRUN_TEMPLATE_MANIFEST too). The run asks the node's own doctor, reads its info and
#     puts its template again through the admin route before the levels.
#   - on a node of its own otherwise (AGENTRUN_CONFIG unset or empty, as regression.sh runs it):
#     one native plane claimed (ACC_SLOT, 0 or auto), a scratch filesystem at --mount (image
#     --image, default 16G), the node file built from deploy/agentrund.example.toml by editing
#     keys, its three processes started and, at the end, torn down by the run's own records.
#     --cloud-hypervisor makes it the linux-kvm-cloudhv population; only the flag chooses it.
#
# Every other flag defaults to its runtime profile variable (AGENTRUN_FIRECRACKER, AGENTRUN_KERNEL,
# AGENTRUN_TOOLS, AGENTRUN_ROOTFS, AGENTRUN_PROBE_V4, AGENTRUN_PROBE_V6, AGENTRUN_DNS_RESOLVER,
# AGENTRUN_CLOUD_HYPERVISOR_KERNEL); --report-dir to AGENTRUN_ACCEPTANCE_DIR. The levels read
# AGENTRUN_TEMPLATE [acceptance; a node of its own always holds `acceptance`], AGENTRUN_SAMPLES [30],
# AGENTRUN_EXEC_SAMPLES [AGENTRUN_SAMPLES], AGENTRUN_TRANSFER_BYTES [256 MiB],
# AGENTRUN_TRANSFER_SAMPLES [5], AGENTRUN_POOL_SIZE [4], AGENTRUN_BASELINES
# [crates/tools/bench/baselines: a directory of baseline files, or one file every level is judged
# by], AGENTRUN_EXCLUSIVE_HOST, AGENTRUN_COMMIT,
# AGENTRUN_BURST_CONCURRENCY [AGENTRUN_BURST_SAMPLES=256] and AGENTRUN_DENSITY_BATCH
# [AGENTRUN_DENSITY_SAMPLES=3, AGENTRUN_DENSITY_SETTLE_SECS=20].
#
# Before the levels, unless --no-build: every test target of the workspace compiles, with warnings
# denied (the Linux-only suites compile nowhere else). A node handed over is asked for its own
# doctor report first.
#
# It measures latency, so it refuses to start beside another node and warns when one appeared
# before it ended. Steps the tree keeps but cannot take yet are counted apart, as unported: the guest
# confinement bench, and the sandboxed-exec level, which is tried and counts as unported only when
# the bench refuses it. The address-space switcher's self-tests boot three guests of their own
# (scripts/aspace-selftests.sh).
#
# The last line is `RESULT passed: <counts>; linux-kvm acceptance; report in <dir>`, or the same
# with `failed`; exit 0 or 1, 2 on a usage error.
# Deliberately no `set -e`: a failed step never stops the run, only a missing precondition does.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 2
# shellcheck source=acceptance-lib.sh
source scripts/acceptance-lib.sh

drill=linux-kvm
image=""
mount_dir=""
report_dir="${AGENTRUN_ACCEPTANCE_DIR:-}"
firecracker="${AGENTRUN_FIRECRACKER:-}"
kernel="${AGENTRUN_KERNEL:-}"
tools="${AGENTRUN_TOOLS:-}"
rootfs="${AGENTRUN_ROOTFS:-}"
probe_v4="${AGENTRUN_PROBE_V4:-}"
probe_v6="${AGENTRUN_PROBE_V6:-}"
dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
cloud_hv=""
cloud_hv_kernel=""
size=16G
port_base=""
no_build=0
prepare_host=0

usage() {
  sed -n '/^# usage:/,/^#          \[--size/{s/^# \{0,1\}//;p;}' "$0" >&2
  exit 2
}
while (( $# > 0 )); do
  case "$1" in
    --image) image="${2:-}"; shift 2 || usage ;;
    --mount) mount_dir="${2:-}"; shift 2 || usage ;;
    --report-dir) report_dir="${2:-}"; shift 2 || usage ;;
    --firecracker) firecracker="${2:-}"; shift 2 || usage ;;
    --kernel) kernel="${2:-}"; shift 2 || usage ;;
    --tools) tools="${2:-}"; shift 2 || usage ;;
    --rootfs) rootfs="${2:-}"; shift 2 || usage ;;
    --probe-v4) probe_v4="${2:-}"; shift 2 || usage ;;
    --probe-v6) probe_v6="${2:-}"; shift 2 || usage ;;
    --dns-resolver) dns_resolver="${2:-}"; shift 2 || usage ;;
    --cloud-hypervisor) cloud_hv="${2:-}"; shift 2 || usage ;;
    --cloud-hypervisor-kernel) cloud_hv_kernel="${2:-}"; shift 2 || usage ;;
    --size) size="${2:-}"; shift 2 || usage ;;
    --port-base) port_base="${2:-}"; shift 2 || usage ;;
    --no-build) no_build=1; shift ;;
    --prepare-host) prepare_host=1; shift ;;
    *) usage ;;
  esac
done
existing=0
[[ -n "${AGENTRUN_CONFIG:-}" ]] && existing=1
if (( existing )); then
  # A node handed over runs the backend its own file names, with the pair that file names.
  [[ -z "${cloud_hv}" ]] \
    || { echo "linux-kvm-acceptance.sh: --cloud-hypervisor: the node AGENTRUN_CONFIG names runs the backend its file names" >&2; usage; }
  if [[ -f "${AGENTRUN_CONFIG}" ]] \
    && [[ "$(acc_toml_get "${AGENTRUN_CONFIG}" vmm backend firecracker 2>/dev/null)" == cloud-hv ]]; then
    cloud_hv="$(acc_toml_get "${AGENTRUN_CONFIG}" vmm.cloud_hv binary "")"
    cloud_hv_kernel="$(acc_toml_get "${AGENTRUN_CONFIG}" vmm.cloud_hv kernel "")"
  fi
elif [[ -n "${cloud_hv}" ]]; then
  [[ -n "${cloud_hv_kernel}" ]] || cloud_hv_kernel="${AGENTRUN_CLOUD_HYPERVISOR_KERNEL:-}"
fi
if [[ -n "${cloud_hv}" ]]; then
  drill=linux-kvm-cloudhv
  [[ -n "${cloud_hv_kernel}" ]] || usage
fi
if (( ! existing )) && { [[ -n "${image}" && -z "${mount_dir}" ]] || [[ -z "${image}" && -n "${mount_dir}" ]]; }; then
  usage
fi
if [[ -n "${port_base}" ]]; then
  [[ "${port_base}" =~ ^[0-9]+$ ]] && (( port_base > 0 && port_base + 2 < 65536 )) || usage
fi
acc_args_checked

[[ -n "${report_dir}" ]] || report_dir="$(mktemp -d "/tmp/${drill}-acceptance.XXXXXX")"
acc_report_init "${report_dir}"

# The verdict; with a node of its own, after its teardown.
finish() {
  acc_result "${drill} acceptance" "${report_dir}"
  exit $?
}
# Every exit prints the verdict; once the scratch exists, the teardown takes this trap's place.
trap finish EXIT

bin="${AGENTRUN_ACCEPTANCE_BIN:-$(realpath -m "${CARGO_TARGET_DIR:-${PWD}/target}")/release}"
acc_require_host curl openssl python3 fuser ss mount nft ip
acc_require_agentrun_runtime "${firecracker}" "${kernel}"
firecracker="${ACC_FIRECRACKER}"
kernel="${ACC_KERNEL}"
vmm_binary="${firecracker}"
if [[ -n "${cloud_hv}" ]]; then
  acc_require_cloud_hypervisor "${cloud_hv}" "${cloud_hv_kernel}"
  cloud_hv="${ACC_CLOUD_HYPERVISOR}"
  cloud_hv_kernel="${ACC_CLOUD_HYPERVISOR_KERNEL}"
  vmm_binary="${cloud_hv}"
  export ACC_TEMPLATE_BACKEND=cloud-hv
fi
acc_note "${drill} of $(git rev-parse HEAD 2>/dev/null || echo unknown) with ${vmm_binary}"

if (( existing )); then
  node_config="${AGENTRUN_CONFIG}"
  acc_require_agentrun_config "${node_config}"
  acc_require_running_agentrun_config "${node_config}"
  endpoint="${AGENTRUN_ENDPOINT:-http://127.0.0.1:2670}"
  admin_token="${AGENTRUN_ADMIN_TOKEN_FILE:-}"
  tenant_token="${AGENTRUN_TENANT_TOKEN_FILE:-}"
  control_token="${AGENTRUN_CONTROL_TOKEN_FILE:-}"
  acc_require_file AGENTRUN_ADMIN_TOKEN_FILE "${admin_token}"
  acc_require_file AGENTRUN_TENANT_TOKEN_FILE "${tenant_token}"
  acc_require_file AGENTRUN_CONTROL_TOKEN_FILE "${control_token}"
  if "${bin}/agentrund" --doctor --config "${node_config}" > "${report_dir}/node-doctor.log" 2>&1; then
    acc_pass "agentrund --doctor accepts the node's host"
  else
    acc_fail "agentrund --doctor refuses the node's host: $(tail -2 "${report_dir}/node-doctor.log" | paste -sd ' ' -)"
  fi
  # The node's info, and its template put through the admin route: the manifest
  # AGENTRUN_TEMPLATE_MANIFEST names (scripts/acceptance-env.sh exports it), or the one the
  # running node's file names for the template, put again as the same content.
  template="${AGENTRUN_TEMPLATE:-acceptance}"
  declared="$(acc_toml_get "${node_config}" "template.artifacts.${template}.remote_rootfs" manifest_path "")"
  manifest="${AGENTRUN_TEMPLATE_MANIFEST:-${declared}}"
  [[ -n "${manifest}" && -s "${manifest}" ]] \
    || acc_die "no remote rootfs manifest for the template ${template}: set AGENTRUN_TEMPLATE_MANIFEST"
  status="$(acc_http GET "${endpoint}/v1/info" "${admin_token}" "" "${report_dir}/info.json")"
  if [[ "${status}" == 200 ]]; then
    acc_pass "the node's info ($(python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); print(d.get("node_id") or d.get("version") or "read")' "${report_dir}/info.json" 2>/dev/null || echo read))"
  else
    acc_fail "GET /v1/info answered ${status}: $(head -c 300 "${report_dir}/info.json" 2>/dev/null)"
  fi
  template_body="{\"backend\": \"${ACC_TEMPLATE_BACKEND:-firecracker}\", \"rootfs\": {\"path\": \"${manifest}\"}, \"mounts\": []}"
  # A template the node's file declares was registered when the node started. One it does not
  # declare is registered by its first put (201) and held by every later one; the node offers no
  # read of a single template, so that first put says which it was.
  if [[ -z "${declared}" ]]; then
    status="$(acc_http PUT "${endpoint}/v1/templates/${template}" "${admin_token}" "${template_body}" \
      "${report_dir}/template-register.json")"
    case "${status}" in
      201) acc_pass "the template ${template} is registered from ${manifest}" ;;
      200) acc_pass "the template ${template} was already held as ${manifest}" ;;
      *) acc_fail "PUT /v1/templates/${template} answered ${status}: $(head -c 300 "${report_dir}/template-register.json" 2>/dev/null)" ;;
    esac
  fi
  # Now held: the same content put again is held as it is.
  status="$(acc_http PUT "${endpoint}/v1/templates/${template}" "${admin_token}" "${template_body}" \
    "${report_dir}/template-put.json")"
  if [[ "${status}" == 200 ]]; then
    acc_pass "the template ${template} is held as ${manifest}, put again as the same content"
  else
    acc_fail "PUT /v1/templates/${template} of the content it holds answered ${status}, not 200: $(head -c 300 "${report_dir}/template-put.json" 2>/dev/null)"
  fi
  # The node is its caller's; another node on the host is the caller's to judge.
  if ! acc_alone "at start"; then
    while IFS= read -r other; do acc_note "WARN not alone on this host at start: ${other}"; done < <(acc_host_others)
  fi
else
  acc_slot_claim 1
  [[ -n "${port_base}" ]] || port_base="$(acc_slot_port 2750)"
  if ! acc_alone "at start"; then
    acc_die "not alone on this host at start ($(acc_host_others | paste -sd ';' -)): a run that measures latency refuses to"
  fi
  [[ -n "${image}" ]] || image="${AGENTRUN_SCRATCH:-/var/tmp}/${drill}-${ACC_SLOT:-0}.img"
  [[ -n "${mount_dir}" ]] || mount_dir="/mnt/arkvm${ACC_SLOT:-0}"
  acc_require_socket_fit "${mount_dir}"
  acc_require_file --tools "${tools}"
  acc_require_file --rootfs "${rootfs}"
  for port in "${port_base}" $(( port_base + 1 )) $(( port_base + 2 )); do
    acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
  done
  for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
    [[ -n "${target}" ]] || acc_die "--probe-v4, --probe-v6 and --dns-resolver are required"
    acc_reachable "${target}" || acc_die "${target} is not reachable; creates would be refused"
  done
  if (( ! no_build )); then
    cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-cli -p agentrun-bench \
      > "${report_dir}/build.log" 2>&1 \
      || acc_die "release build failed: $(tail -3 "${report_dir}/build.log" | paste -sd ' ' -)"
  fi

  teardown() {
    acc_stop_checked node
    acc_kill_on_scratch "${vmm_binary}"
    acc_close_backings "${mount_dir}/run"
    acc_stop_checked node-remote
    acc_stop_checked node-net
    acc_stop_egress_workers
    [[ -d "${mount_dir}/config" ]] && cp -r "${mount_dir}/config" "${report_dir}/" 2>/dev/null
    acc_scratch_destroy "${vmm_binary}"
    acc_cgroup_tree_destroy "${report_dir}/node.log"
    acc_native_net_destroy "${report_dir}/node.log"
    finish
  }
  acc_scratch_create_fs "${image}" "${mount_dir}" "${size}" "${ACC_SCRATCH_FS:-ext4}"
  trap teardown EXIT

  secrets="${mount_dir}/secrets"
  config_dir="${mount_dir}/config"
  mkdir -p "${mount_dir}/node" "${mount_dir}/artifacts" "${secrets}" "${config_dir}"
  chmod 0700 "${secrets}"
  # Every VMM's account passes through the data directory to its run directory.
  chmod 0711 "${mount_dir}"
  env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR="${mount_dir}/node" AGENTRUN_ARTIFACT_ROOT="${mount_dir}/artifacts" \
    scripts/doctor.sh > "${report_dir}/doctor.log" 2>&1 \
    || acc_die "scripts/doctor.sh failed: $(grep '^FAIL' "${report_dir}/doctor.log" | paste -sd ';' -)"
  cp --reflink=auto "${rootfs}" "${mount_dir}/rootfs.ext4" && chmod 0444 "${mount_dir}/rootfs.ext4" \
    || acc_die "cannot copy --rootfs onto the scratch"
  acc_stage_tools "${tools}" "${mount_dir}"
  tools="${ACC_TOOLS}"
  for name in admin-token control-token tenant-token ingress-forwarding-key; do
    acc_secret "${secrets}/${name}"
  done
  cp deploy/deny.always.example "${config_dir}/deny.always"

  # The node file: the shipped example, production configuration, with only what this host and
  # this run must name edited in.
  node_config="${config_dir}/node.toml"
  cp deploy/agentrund.example.toml "${node_config}"
  acc_node_dirs "${node_config}" "${mount_dir}/node"
  acc_toml_set "${node_config}" node run_dir "\"${mount_dir}/run\""
  acc_toml_set "${node_config}" api listen "\"127.0.0.1:${port_base}\""
  # The shipped example names a production host: a TLS identity, its disks as volumes, a host
  # reserve larger than a scratch, its own paths and addresses. This run reaches its node over
  # http on loopback and keeps everything the node writes on its scratch.
  acc_toml_set "${node_config}" api transport '"loopback-cleartext"'
  acc_toml_set "${node_config}" api advertise "\"127.0.0.1:${port_base}\""
  acc_toml_drop "${node_config}" tls
  acc_toml_set "${node_config}" network.ingress transport '"loopback-cleartext"'
  acc_toml_drop "${node_config}" network.ingress.tls
  : > "${config_dir}/internal-allow.list"
  acc_toml_set "${node_config}" network internal_allow_file "\"${config_dir}/internal-allow.list\""
  acc_toml_set "${node_config}" network.audit file "\"${mount_dir}/run/net/egress-audit.jsonl\""
  acc_toml_drop "${node_config}" capacity.disk.volumes
  acc_toml_set "${node_config}" capacity.disk node_reserve_mib 0
  acc_toml_set "${node_config}" hydration dirs '[]'
  acc_toml_set "${node_config}" remote_block sparse_cache_dir "\"${mount_dir}/node/sparse-chunks\""
  acc_toml_drop "${node_config}" artifact_storage.origin
  acc_toml_set "${node_config}" vmm.firecracker binary "\"$(readlink -f "${firecracker}")\""
  acc_toml_set "${node_config}" vmm.firecracker kernel "\"$(readlink -f "${kernel}")\""
  if [[ -n "${cloud_hv}" ]]; then
    acc_toml_set "${node_config}" vmm backend '"cloud-hv"'
    # The example carries the Cloud Hypervisor table commented out.
    grep -qxF '[vmm.cloud_hv]' "${node_config}" || printf '\n[vmm.cloud_hv]\n' >> "${node_config}"
    acc_toml_set "${node_config}" vmm.cloud_hv binary "\"$(readlink -f "${cloud_hv}")\""
    acc_toml_set "${node_config}" vmm.cloud_hv kernel "\"$(readlink -f "${cloud_hv_kernel}")\""
    acc_toml_set "${node_config}" snapshot mode '"anon"'
  fi
  acc_toml_set "${node_config}" vmm tools_drive "\"$(readlink -f "${tools}")\""
  acc_toml_set "${node_config}" artifact_storage root "\"${mount_dir}/artifacts\""
  acc_toml_drop "${node_config}" template.artifacts
  acc_toml_set "${node_config}" network deny_always_file "\"${config_dir}/deny.always\""
  acc_toml_set "${node_config}" network.ingress listen "\"127.0.0.1:$(( port_base + 1 ))\""
  acc_toml_set "${node_config}" network.ingress advertise "\"127.0.0.1:$(( port_base + 1 ))\""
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
  # The default network on every create: a create that names no network runs under this policy
  # (the always-denied destinations still apply).
  cat >> "${node_config}" <<EOF

[[auth.tenants]]
name = "accept01"
token_file = "${secrets}/tenant-token"

[network.default_policy]
deny = []

[network.default_policy.allow]
mode = "unrestricted"
EOF
  acc_overlay_template "${node_config}" acceptance "${mount_dir}/rootfs.ext4" "${mount_dir}" "${bin}" \
    || acc_die "cannot make the acceptance overlay template"
  acc_toml_valid "${node_config}" || acc_die "the node file ${node_config} does not parse"
  if (( prepare_host )); then
    "${bin}/agentrund" --setup-host --config "${node_config}" > "${report_dir}/setup-host.log" 2>&1 \
      || acc_die "agentrund --setup-host failed: $(tail -2 "${report_dir}/setup-host.log" | paste -sd ' ' -)"
  fi
  "${bin}/agentrund" --config "${node_config}" --check > "${report_dir}/check.log" 2>&1 \
    || acc_die "agentrund refuses the configuration: $(tail -2 "${report_dir}/check.log" | paste -sd ' ' -)"

  acc_start_remote node "${report_dir}/remote.log" "${bin}/agentrund" "${node_config}"
  acc_wait_remote "${mount_dir}/run" node-remote 120 \
    || acc_die "the remote process did not serve: $(tail -3 "${report_dir}/remote.log" | paste -sd ' ' -)"
  acc_start_net node "${report_dir}/net.log" "${bin}/agentrund" "${node_config}"
  acc_wait_net "${mount_dir}/run" node-net 60 \
    || acc_die "the network process did not bind: $(tail -3 "${report_dir}/net.log" | paste -sd ' ' -)"
  acc_start_node node "${report_dir}/node.log" env RUST_LOG=agentrun=info,warn "${bin}/agentrund" --config "${node_config}"
  acc_wait_port "${port_base}" node 240 \
    || acc_die "the node did not listen: $(acc_log_plain "${report_dir}/node.log" | tail -3 | paste -sd ' ' -)"
  acc_wait_ready "${port_base}" node 240 \
    || acc_die "the node did not become ready: $(acc_log_plain "${report_dir}/node.log" | tail -3 | paste -sd ' ' -)"
  # A latency measurement must not race the template's decode to a local file.
  acc_wait_overlay_decoded "${report_dir}/node.log" \
    || acc_die "the node did not decode the template acceptance"
  endpoint="http://127.0.0.1:${port_base}"
  admin_token="${secrets}/admin-token"
  tenant_token="${secrets}/tenant-token"
  control_token="${secrets}/control-token"
  template=acceptance
  # The snapshot level restores the template's startup checkpoint, which a node builds only when
  # asked: built here at the shape every level boots (the bench's 2 vCPUs and 2048 MiB).
  status="$(acc_http POST "${endpoint}/v1/templates/${template}/startup" "${admin_token}" \
    '{"vcpus": 2, "mem_mib": 2048}' "${report_dir}/startup.json")"
  if [[ "${status}" == 200 ]]; then
    acc_pass "the startup checkpoint of ${template} is built"
  else
    acc_fail "the startup checkpoint of ${template} was not built (${status}):" \
      "$(head -c 300 "${report_dir}/startup.json" 2>/dev/null)"
  fi
fi

# The levels: the same runs and flags as the source bench's authoritative single-node acceptance.
bench="${bin}/agentrun-bench"
[[ -x "${bench}" ]] || acc_die "${bench} is not built"
samples="${AGENTRUN_SAMPLES:-30}"
baselines="${AGENTRUN_BASELINES:-${PWD}/crates/tools/bench/baselines}"
common=(--endpoint "${endpoint}" --token-file "${tenant_token}" --admin-token-file "${admin_token}"
  --control-token-file "${control_token}" --template "${template}"
  --pool-size "${AGENTRUN_POOL_SIZE:-4}")
# A host attested exclusive decides: a run the bench finds not authoritative there (another run
# seen, a stall past the baseline's) fails. On a host not attested, every run is shared by
# definition, so the bench is not asked to require authority: a correct measurement passes, and a
# level past its baseline is a warning.
authority=()
if [[ "${AGENTRUN_EXCLUSIVE_HOST:-0}" == 1 ]]; then
  authority=(--require-authoritative)
  common+=(--exclusive-host "${authority[@]}")
else
  acc_note "NOTE the levels are advisory: the host was not attested exclusive (AGENTRUN_EXCLUSIVE_HOST is not 1)"
fi
[[ -n "${AGENTRUN_COMMIT:-}" ]] && common+=(--commit "${AGENTRUN_COMMIT}")

level() { # <name> <bench flags...>: one level to <name>.json, judged by its baseline where one exists
  local name="$1" status=0
  shift
  local -a judge=()
  # A baseline file, or a directory of them read as one: the bench picks the level's entry by
  # its host key, and judges nothing where it holds none.
  if [[ -e "${baselines}" ]]; then
    judge=(--baselines "${baselines}")
  fi
  "${bench}" "${common[@]}" "$@" ${judge[@]+"${judge[@]}"} --output "${report_dir}/${name}.json" \
    > "${report_dir}/${name}.log" 2>&1 || status=$?
  case "${status}" in
    0) acc_pass "the ${name} level ($(tail -1 "${report_dir}/${name}.log"))" ;;
    1)
      if [[ "${AGENTRUN_EXCLUSIVE_HOST:-0}" == 1 ]]; then
        acc_fail "the ${name} level regressed past its baseline; see ${report_dir}/${name}.log"
      else
        acc_note "WARN the ${name} level is past its baseline (advisory: the host was not attested exclusive)"
      fi
      ;;
    4) acc_fail "the ${name} level is not authoritative on a host attested exclusive: $(grep -m1 'does not count' "${report_dir}/${name}.log")" ;;
    *) acc_fail "the ${name} level failed (${status}): $(tail -1 "${report_dir}/${name}.log")" ;;
  esac
}

# ported_step <step> <log> <command...>: a step this tree may not have ported. Its own refusal of
# what it was asked decides: refused, the step is not yet ported; run and failed, it failed.
ported_step() {
  local step="$1" log="$2" status=0 refusal
  shift 2
  "$@" > "${log}" 2>&1 || status=$?
  if (( status == 0 )); then
    acc_pass "${step}"
    return 0
  fi
  refusal="$(grep -m1 -iE "invalid value|unrecognized|unexpected argument|unknown (level|argument|subcommand)|not (yet )?ported|unsupported" "${log}")"
  if [[ -n "${refusal}" ]]; then
    acc_unported "${step}" "${refusal}"
  else
    acc_fail "${step} failed (${status}); see ${log}"
  fi
}

# Every test target compiles, the Linux-only ones included, before anything is measured.
if (( ! no_build )); then
  if cargo test --locked --workspace --no-run --config 'build.rustflags=["-Dwarnings"]' \
    > "${report_dir}/test-build.log" 2>&1; then
    acc_pass "every test target of the workspace compiles"
  else
    acc_fail "the workspace's test targets do not compile: $(grep -m1 -E '^error' "${report_dir}/test-build.log" || tail -1 "${report_dir}/test-build.log")"
  fi
fi

level template --level template --samples "${samples}"
level snapshot --level snapshot --samples "${samples}"
level warm --level warm --samples "${samples}"
level exec --level exec --samples "${AGENTRUN_EXEC_SAMPLES:-${samples}}"
if [[ -n "${AGENTRUN_BURST_CONCURRENCY:-}" ]]; then
  level burst --level snapshot --samples "${AGENTRUN_BURST_SAMPLES:-256}" --concurrency "${AGENTRUN_BURST_CONCURRENCY}"
fi
if [[ -n "${AGENTRUN_DENSITY_BATCH:-}" ]]; then
  level density --level density --vcpus 2 --mem-mib 2048 --batch-size "${AGENTRUN_DENSITY_BATCH}" \
    --samples "${AGENTRUN_DENSITY_SAMPLES:-3}" --density-settle-secs "${AGENTRUN_DENSITY_SETTLE_SECS:-20}"
fi
ported_step "the sandboxed-exec level" "${report_dir}/sandboxed-exec.log" \
  "${bench}" "${common[@]}" --level sandboxed-exec --samples "${samples}" --output "${report_dir}/sandboxed-exec.json"

# The paths into a guest. Its end of a stream is a program of its own, linked statically: the
# template may have another C library than this host, or none.
paths_bench="${bin}/agentrun-bench-guest-paths"
guest_target="$(uname -m)-unknown-linux-musl"
guest_program="$(dirname "${bin}")/${guest_target}/release/agentrun-bench-guest"
if (( ! no_build )); then
  cargo build --locked --release -p agentrun-bench --bin agentrun-bench-guest-paths \
    --bin agentrun-bench-vsock-device \
    > "${report_dir}/guest-build.log" 2>&1
  cargo build --locked --release -p agentrun-bench-guest --target "${guest_target}" \
    >> "${report_dir}/guest-build.log" 2>&1
fi
guest_paths() { # <part> <flags...>: one part of the bench, judged by whether it measured every kind
  local part="$1" log="${report_dir}/guest-$1.log"
  shift
  if "${paths_bench}" --endpoint "${endpoint}" --token-file "${tenant_token}" --template "${template}" \
    ${attested[@]+"${attested[@]}"} --output "${report_dir}/guest-${part}.json" "${part}" "$@" \
    > "${log}" 2>&1; then
    acc_pass "the guest ${part} bench"
  else
    acc_fail "the guest ${part} bench: $(tail -1 "${log}")"
  fi
}
attested=()
[[ "${AGENTRUN_EXCLUSIVE_HOST:-0}" == 1 ]] && attested=(--exclusive-host)
if [[ -x "${paths_bench}" && -x "${guest_program}" ]]; then
  guest_paths commands --samples "${AGENTRUN_EXEC_SAMPLES:-${samples}}" --user nobody
  guest_paths transfer --guest-program "${guest_program}" \
    --bytes "${AGENTRUN_TRANSFER_BYTES:-268435456}" --samples "${AGENTRUN_TRANSFER_SAMPLES:-5}"
else
  acc_fail "the guest benches are not built: ${paths_bench}, and ${guest_program} for the guest"
fi
acc_vsock_device firecracker "${firecracker}" "${kernel}" "${bin}/agentrun-bench-vsock-device" "${guest_program}"
acc_unported "the guest confinement bench" "no confinement above the default is built, so none has a cost"

# The address-space switcher's self-tests, on the runtime's own kernel. A PVM host runs the PVM
# recipe's guest kernel, which carries no switcher.
if [[ -d /sys/module/kvm_pvm ]]; then
  acc_skip "the address-space switcher's self-tests: the PVM guest kernel carries no switcher"
elif scripts/aspace-selftests.sh --firecracker "${firecracker}" --kernel "${kernel}" \
  --report-dir "${report_dir}/aspace-selftests" > "${report_dir}/aspace-selftests.log" 2>&1; then
  acc_pass "the address-space switcher's self-tests"
else
  acc_fail "the address-space switcher's self-tests: $(grep -m1 -E "^FAIL|^aspace-selftests:" "${report_dir}/aspace-selftests.log")"
fi

if ! acc_alone "at end"; then
  while IFS= read -r other; do acc_note "WARN not alone on this host at end: ${other}"; done < <(acc_host_others)
fi
exit 0
