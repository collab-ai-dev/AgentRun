#!/usr/bin/env bash
# Android guests on one standalone node.
#
# For each --oci NAME=LAYOUT, a layout that holds one 64-bit Redroid image and that the caller made
# (`skopeo copy docker://redroid/redroid:16.0.0_64only-latest oci:DIR`; this script pulls nothing):
#
#   template   the producer (agentrun-oci-template) makes an overlay root of it whose disk passes
#              `e2fsck -fn`, and the encoder names the Android runtime in the root's document
#   boot       a cold boot answers only once Android reports its boot completed. The guest's root is
#              an overlay, Android's init runs in the agent's workload cgroup, and a command in
#              Android's namespaces reads a property, takes a screenshot and injects a tap
#   egress     with --egress-host, Android resolves the host by name and gets an HTTP answer from
#              it over each family its guests have, and its browser opens https://HOST/. The
#              screenshot of the browser is kept for a person to read: no step judges it
#   refusals   a pause without the memory and an environment are refused, and the sandbox runs on
#   lifecycle  Android answers after a pause and a resume, and in a fork
#   startup    a startup snapshot is taken after Android's boot, and a sandbox restored from it
#              answers at once. --restores N restores it N times in turn, each timed
#
# Run it once with AGENTRUN_NATIVE_PROFILE=dual-stack and once with ipv6-only: over IPv6 alone
# Android learns its resolver in another way, needs global addresses (--guest-ipv6) and a resolver
# that has an IPv6 address.
#
# Every step is a PASS or FAIL line of <report>/summary.txt; the last line is the RESULT. The exit
# status is 1 when any step failed. A missing precondition ends the run at once.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 1
# shellcheck source=acceptance-lib.sh
source scripts/acceptance-lib.sh
# shellcheck source=acceptance-env.sh
source scripts/acceptance-env.sh

usage() {
  cat >&2 <<'USAGE'
usage: scripts/android-acceptance.sh --image FILE --mount DIR --kernel VMLINUX
         --oci NAME=LAYOUT [--oci …] [--tools IMAGE] [--firecracker BINARY]
         [--probe-v4 HOST:PORT] [--probe-v6 [ADDR]:PORT] [--dns-resolver ADDR:PORT]
         [--egress-host HOST] [--guest-ipv6 CIDR] [--mem-mib MIB] [--restores N] [--size SIZE]
         [--template-size SIZE] [--port-base PORT] [--report-dir DIR] [--no-build]

  --image FILE         scratch filesystem image to create; must not exist
  --mount DIR          where it is mounted; absent or empty, at most 46 bytes
  --kernel VMLINUX     the kernel of scripts/guest/build-kernel.sh --recipe android-x86_64
  --oci NAME=LAYOUT    an OCI layout holding one Redroid image; NAME is [a-z0-9][a-z0-9-]*
  --egress-host HOST   a host with addresses of both families that answers HTTP on port 80 and
                       HTTPS on 443 (none: no egress step)
  --guest-ipv6 CIDR    the guests' /126 of global addresses, which ipv6-only needs
  --mem-mib MIB        every guest's memory (4096)
  --restores N         restores of each startup snapshot (1)
  --size SIZE          scratch filesystem size (64G)
  --template-size SIZE each template's writable disk (8G)
  --port-base PORT     node API; +1 the node ingress; +2 checked free (2740 + 1000 x slot)
USAGE
  exit 2
}

image=
mount_dir=
firecracker="${AGENTRUN_FIRECRACKER:-}"
kernel=
tools="${AGENTRUN_TOOLS:-}"
probe_v4="${AGENTRUN_PROBE_V4:-}"
probe_v6="${AGENTRUN_PROBE_V6:-}"
dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
egress_host=
guest_ipv6=
mem_mib=4096
restores=1
size=64G
template_size=8G
port_base=
report_dir=
no_build=0
oci_names=()
oci_layouts=()

while (($#)); do
  case "$1" in
    --image) image="${2:-}"; shift 2 || usage ;;
    --mount) mount_dir="${2:-}"; shift 2 || usage ;;
    --firecracker) firecracker="${2:-}"; shift 2 || usage ;;
    --kernel) kernel="${2:-}"; shift 2 || usage ;;
    --tools) tools="${2:-}"; shift 2 || usage ;;
    --probe-v4) probe_v4="${2:-}"; shift 2 || usage ;;
    --probe-v6) probe_v6="${2:-}"; shift 2 || usage ;;
    --dns-resolver) dns_resolver="${2:-}"; shift 2 || usage ;;
    --egress-host) egress_host="${2:-}"; shift 2 || usage ;;
    --guest-ipv6) guest_ipv6="${2:-}"; shift 2 || usage ;;
    --mem-mib) mem_mib="${2:-}"; shift 2 || usage ;;
    --restores) restores="${2:-}"; shift 2 || usage ;;
    --size) size="${2:-}"; shift 2 || usage ;;
    --template-size) template_size="${2:-}"; shift 2 || usage ;;
    --port-base) port_base="${2:-}"; shift 2 || usage ;;
    --report-dir) report_dir="${2:-}"; shift 2 || usage ;;
    --no-build) no_build=1; shift ;;
    --oci)
      [[ "${2:-}" == *=* ]] || usage
      oci_names+=("${2%%=*}")
      oci_layouts+=("${2#*=}")
      shift 2
      ;;
    *) usage ;;
  esac
done

acc_slot_claim 1
[[ -n "${port_base}" ]] || port_base=$(acc_slot_port 2740)
[[ -n "${image}" && -n "${mount_dir}" && -n "${firecracker}" && -n "${kernel}" && -n "${tools}" ]] || usage
[[ -n "${probe_v4}" && -n "${probe_v6}" && -n "${dns_resolver}" ]] || usage
(( ${#oci_names[@]} > 0 )) || usage
[[ "${port_base}" =~ ^[0-9]+$ ]] && (( port_base > 0 && port_base + 2 < 65536 )) || usage
[[ "${mem_mib}" =~ ^[0-9]+$ && "${restores}" =~ ^[1-9][0-9]*$ ]] || usage
[[ -z "${egress_host}" || "${egress_host}" =~ ^[A-Za-z0-9.-]+$ ]] || usage
[[ -z "${guest_ipv6}" || "${guest_ipv6}" =~ ^[0-9a-fA-F:]+/126$ ]] || usage
for name in "${oci_names[@]}"; do
  [[ "${name}" =~ ^[a-z0-9][a-z0-9-]*$ ]] || usage
done
profile=$(acc_native_profile) || usage
# The families the guests have, over each of which Android's egress is checked.
case "${profile%% *}" in
  ipv6-only)
    [[ -n "${guest_ipv6}" ]] \
      || acc_die "Android without IPv4 needs --guest-ipv6: it takes no unique local address as global"
    [[ "${dns_resolver}" == \[*\]:* ]] \
      || acc_die "Android without IPv4 needs an IPv6 --dns-resolver: a router's advertisement names no other"
    families=(6)
    ;;
  ipv4-only) families=(4) ;;
  *) families=(4 6) ;;
esac
acc_args_checked

[[ -n "${report_dir}" ]] || report_dir=$(mktemp -d /tmp/android-acceptance.XXXXXX)
acc_report_init "${report_dir}"
node_port=${port_base}
ingress_port=$((port_base + 1))
endpoint="http://127.0.0.1:${node_port}"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"
config="${mount_dir}/config"
secrets="${mount_dir}/secrets"
node_toml="${config}/node.toml"

acc_require_host curl openssl python3 fuser ss mount e2fsck df
acc_require_agentrun_runtime "${firecracker}" "" "${kernel}"
firecracker="${ACC_FIRECRACKER}"
kernel="${ACC_ANDROID_KERNEL}"
acc_require_file "--tools" "${tools}"
acc_require_file "--tools manifest" "${tools}.manifest"
for i in "${!oci_names[@]}"; do
  acc_require_file "--oci ${oci_names[$i]}" "${oci_layouts[$i]}/index.json"
done
acc_require_socket_fit "${mount_dir}"
for port in "${node_port}" "${ingress_port}" "$((port_base + 2))"; do
  acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
done
for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  acc_reachable "${target}" || acc_die "${target} is not reachable; creates would be refused"
done
if (( ! no_build )); then
  cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-cli > "${report_dir}/build.log" 2>&1 \
    || acc_die "release build failed: $(tail -n 3 "${report_dir}/build.log" | tr '\n' ' ')"
fi

teardown() {
  acc_stop_checked node
  acc_kill_on_scratch "${firecracker}"
  acc_close_backings "${mount_dir}/run"
  acc_stop_checked node-remote
  acc_stop_checked node-net
  [[ -d "${mount_dir}/config" ]] && cp -r "${mount_dir}/config" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${firecracker}"
  acc_cgroup_tree_destroy "${report_dir}/node.log"
  acc_native_net_destroy "${report_dir}/node.log"
  acc_result "android acceptance" "${report_dir}"
  exit $?
}

acc_scratch_create "${image}" "${mount_dir}" "${size}"
trap teardown EXIT
mkdir -p "${mount_dir}/node" "${mount_dir}/artifacts" "${secrets}" "${config}" \
  "${mount_dir}/templates" "${mount_dir}/origin"
chmod 0700 "${secrets}"

env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR="${mount_dir}/node" AGENTRUN_ARTIFACT_ROOT="${mount_dir}/artifacts" \
  scripts/doctor.sh > "${report_dir}/doctor.log" 2>&1 \
  || acc_die "scripts/doctor.sh failed: $(grep FAIL "${report_dir}/doctor.log" | tr '\n' ' ')"

acc_stage_tools "${tools}" "${mount_dir}"
for secret in admin-token control-token tenant-token ingress-forwarding-key; do
  acc_secret "${secrets}/${secret}"
done
cp deploy/deny.always.example "${config}/deny.always"
: > "${config}/internal-allow.list"

# --- helpers ------------------------------------------------------------------------------------

# A create waits for the whole of Android's boot, which a node bounds at 180 seconds.
tenant() {
  "${bin}/agentrun" --endpoint "${endpoint}" --token-file "${secrets}/tenant-token" \
    --request-timeout-secs 300 --attempts 1 sandbox "$@"
}
admin() { # <method> <path> <JSON body>
  curl -sS --fail-with-body --max-time 900 -X "$1" -H "content-type: application/json" \
    -H "Authorization: Bearer $(cat "${secrets}/admin-token")" --data "$3" "${endpoint}$2"
}
# The CLI has no fork command.
fork() { # <sandbox>
  curl -sS --fail-with-body --max-time 300 -X POST -H "content-type: application/json" \
    -H "Authorization: Bearer $(cat "${secrets}/tenant-token")" \
    -H "Idempotency-Key: $(cat /proc/sys/kernel/random/uuid)" \
    --data '{"count": 1}' "${endpoint}/v1/sandboxes/$1:fork"
}
sandbox_ids() { grep -oE "ar1-[0-9a-z]{8}-[0-9a-z]{25}-[0-9a-z]{8}"; }
succeeds() { # <description> <command...>
  local description="$1"
  shift
  if "$@" >> "${report_dir}/cli.log" 2>&1; then acc_pass "${description}"; else acc_fail "${description}"; fi
}
refused() { # <description> <words of the refusal> <command...>
  local description="$1" words="$2" answer
  shift 2
  if answer=$("$@" 2>&1); then
    acc_fail "${description}: it was not refused"
  elif [[ "${answer}" == *"${words}"* ]]; then
    acc_pass "${description}"
  else
    acc_fail "${description}: refused with $(tail -n 1 <<< "${answer}"), not \"${words}\""
  fi
  printf '%s\n' "${answer}" >> "${report_dir}/cli.log"
}
tools_bin=/run/agentrun-tools/bin
# A program of the tools drive, in the agent's own namespaces.
guest() { # <sandbox> <busybox applet and arguments...>
  local id="$1"
  shift
  tenant exec "${id}" -- "${tools_bin}/busybox" "$@" 2>> "${report_dir}/cli.log"
}
# A command line of Android's shell, in Android's namespaces.
android() { # <sandbox> <command line>
  tenant exec "$1" -- "${tools_bin}/agentrun-agent" --android-exec -- /system/bin/sh -c "$2" \
    2>> "${report_dir}/cli.log"
}
last_line() { tail -n 1 | tr -d '\r'; }

# Android answers: its boot is complete, a screenshot is taken and a tap lands.
android_answers() { # <name> <sandbox> <when>
  acc_expect "$1: Android reports its boot completed $3" 1 \
    "$(android "$2" 'getprop sys.boot_completed' | last_line)"
  succeeds "$1: a screenshot is taken $3" android "$2" \
    'screencap -p /data/local/tmp/acceptance.png && [ -s /data/local/tmp/acceptance.png ]'
  succeeds "$1: a tap is injected $3" android "$2" 'input tap 360 640'
}

# Android reaches the host by its name over each family. The input of nc stays open while the
# answer comes: one that ends would close the connection to the server before it answered.
android_egress() { # <name> <sandbox> <when>
  local family status request="GET / HTTP/1.1\\r\\nHost: ${egress_host}\\r\\nConnection: close\\r\\n\\r\\n"
  [[ -n "${egress_host}" ]] || return 0
  for family in "${families[@]}"; do
    status=$(android "$2" "(printf '${request}'; sleep 5) | nc -${family} -w 8 ${egress_host} 80 | head -n 1" | last_line)
    if [[ "${status}" == HTTP/* ]]; then
      acc_pass "$1: Android gets an answer from ${egress_host} over IPv${family} $3 (${status})"
    else
      acc_fail "$1: Android gets no answer from ${egress_host} over IPv${family} $3: ${status:-nothing}"
    fi
  done
}

android_browser() { # <name> <sandbox>
  local started shot="${report_dir}/$1.browser.png"
  [[ -n "${egress_host}" ]] || return 0
  started=$(android "$2" "am force-stop org.chromium.webview_shell; am start -W -a android.intent.action.VIEW -d https://${egress_host}/ 2>&1 | grep -c 'Status: ok'" | last_line)
  acc_expect "$1: the browser starts on https://${egress_host}/" 1 "${started}"
  android "$2" 'sleep 15; screencap -p /data/local/tmp/browser.png && base64 /data/local/tmp/browser.png' \
    | base64 -di > "${shot}" 2>> "${report_dir}/cli.log"
  if [[ "$(head -c 4 "${shot}" | tail -c 3)" == PNG ]]; then
    acc_note "$1: ${shot} shows what the browser loaded, for a person to read"
  else
    acc_fail "$1: no screenshot of the browser"
  fi
}

# --- produce and encode every image -------------------------------------------------------------

manifests=()
for i in "${!oci_names[@]}"; do
  name="${oci_names[$i]}"
  root="${mount_dir}/templates/${name}"
  manifests+=("")
  if ! made=$(acc_android_root "${oci_layouts[$i]}" "${root}" "${bin}" "${template_size}" 2>&1); then
    acc_fail "${name}: ${made}"
    continue
  fi
  # The library names what it made in this shell alone where it runs in it.
  _acc_overlay_found "${root}"
  acc_pass "${name}: the producer made the template, e2fsck -fn finds its disk clean, and it is encoded"
  acc_expect "${name}: the root's document names the Android runtime" android "$(acc_root_system)"
  manifests[i]="${ACC_OVERLAY_MANIFEST}"
done
first=
for i in "${!oci_names[@]}"; do
  [[ -n "${manifests[$i]}" ]] && { first="${i}"; break; }
done
[[ -n "${first}" ]] || acc_die "no image made a template; the node has nothing to serve"

# --- the node -----------------------------------------------------------------------------------

cp deploy/agentrund.example.toml "${node_toml}"
acc_node_dirs "${node_toml}" "${mount_dir}/node"
acc_toml_set "${node_toml}" node run_dir "\"${mount_dir}/run\""
acc_toml_set "${node_toml}" api listen "\"127.0.0.1:${node_port}\""
acc_toml_set "${node_toml}" vmm.firecracker binary "\"$(readlink -f "${firecracker}")\""
acc_toml_set "${node_toml}" vmm.firecracker kernel "\"$(readlink -f "${kernel}")\""
acc_toml_set "${node_toml}" vmm tools_drive "\"$(readlink -f "${ACC_TOOLS}")\""
acc_toml_set "${node_toml}" artifact_storage root "\"${mount_dir}/artifacts\""
acc_toml_drop "${node_toml}" template.artifacts
acc_toml_set "${node_toml}" network deny_always_file "\"${config}/deny.always\""
acc_toml_set "${node_toml}" network.ingress listen "\"127.0.0.1:${ingress_port}\""
acc_toml_set "${node_toml}" network.ingress advertise "\"127.0.0.1:${ingress_port}\""
acc_toml_set "${node_toml}" network.ingress forwarded_metadata_key_file "\"${secrets}/ingress-forwarding-key\""
acc_toml_set "${node_toml}" network.native dns_resolver "\"${dns_resolver}\""
acc_native_plane "${node_toml}"
[[ -z "${guest_ipv6}" ]] || acc_toml_set "${node_toml}" network.native guest_ipv6_cidr "\"${guest_ipv6}\""
acc_slot_node "${node_toml}" node1
acc_toml_set "${node_toml}" network.probes ipv4_endpoint "\"${probe_v4}\""
acc_toml_set "${node_toml}" network.probes ipv6_endpoint "\"${probe_v6}\""
acc_toml_set "${node_toml}" auth admin_token_file "\"${secrets}/admin-token\""
acc_toml_set "${node_toml}" auth control_token_file "\"${secrets}/control-token\""
acc_ticket_keys "${node_toml}" "${secrets}"
acc_toml_drop "${node_toml}" auth.tenants
# The shipped example names a production host: a TLS identity, its disks as volumes, a host
# reserve larger than a scratch, its own paths and addresses. A drill's node serves cleartext on
# loopback and keeps everything it writes on its scratch.
data=$(python3 -I -c 'import sys, tomllib; c = tomllib.load(open(sys.argv[1], "rb"))["node"]; print((c.get("data_dirs") or [c["system_dir"]])[0])' "${node_toml}")
acc_toml_set "${node_toml}" api transport '"loopback-cleartext"'
acc_toml_set "${node_toml}" api advertise "\"127.0.0.1:${node_port}\""
acc_toml_drop "${node_toml}" tls
acc_toml_set "${node_toml}" network.ingress transport '"loopback-cleartext"'
acc_toml_drop "${node_toml}" network.ingress.tls
acc_toml_set "${node_toml}" network internal_allow_file "\"${config}/internal-allow.list\""
acc_toml_set "${node_toml}" network.audit file "\"${mount_dir}/run/net/egress-audit.jsonl\""
acc_toml_drop "${node_toml}" capacity.disk.volumes
acc_toml_set "${node_toml}" capacity.disk node_reserve_mib 0
acc_toml_set "${node_toml}" hydration dirs "[\"${data}/hydrated\"]"
acc_toml_set "${node_toml}" remote_block sparse_cache_dir "\"${data}/sparse-chunks\""
acc_toml_set "${node_toml}" remote_block.range_provider enabled false
acc_toml_set "${node_toml}" artifact_storage.origin root "\"${mount_dir}/origin\""
acc_toml_drop "${node_toml}" mounts
cat >> "${node_toml}" <<TOML

[vmm.firecracker.runtime.platform]
os = "android"
architecture = "x86_64"

[vmm.firecracker.runtime.boot]
kind = "linux_kernel"

[[auth.tenants]]
name = "accept01"
token_file = "${secrets}/tenant-token"

[template.artifacts.${oci_names[$first]}]
backend = "firecracker"
mounts = []

[template.artifacts.${oci_names[$first]}.remote_rootfs]
manifest_path = "${manifests[$first]}"
TOML
acc_toml_valid "${node_toml}" || acc_die "the node file does not parse"
"${bin}/agentrund" --config "${node_toml}" --check > "${report_dir}/check.log" 2>&1 \
  || acc_die "agentrund refuses the configuration: $(tail -n 2 "${report_dir}/check.log" | tr '\n' ' ')"

acc_start_remote node "${report_dir}/remote.log" "${bin}/agentrund" "${node_toml}"
acc_wait_remote "${mount_dir}/run" node-remote 120 \
  || acc_die "the remote process did not serve: $(tail -n 3 "${report_dir}/remote.log" | tr '\n' ' ')"
acc_start_net node "${report_dir}/net.log" "${bin}/agentrund" "${node_toml}"
acc_wait_net "${mount_dir}/run" node-net 60 \
  || acc_die "the network process did not bind: $(tail -n 3 "${report_dir}/net.log" | tr '\n' ' ')"
acc_start_node node "${report_dir}/node.log" env RUST_LOG=agentrun=info,warn "${bin}/agentrund" --config "${node_toml}"
acc_wait_port "${node_port}" node 240 \
  || acc_die "the node did not listen: $(tail -n 3 "${report_dir}/node.log" | tr '\n' ' ')"
acc_wait_ready "${node_port}" node 240 \
  || acc_die "the node did not become ready: $(tail -n 3 "${report_dir}/node.log" | tr '\n' ' ')"
acc_wait_templates "${report_dir}/node.log" \
  || acc_fail "the node does not hold every template of its file"

# --- Android from each image ----------------------------------------------------------------------

shape=(--vcpus 2 --mem-mib "${mem_mib}")
for i in "${!oci_names[@]}"; do
  name="${oci_names[$i]}"
  [[ -n "${manifests[$i]}" ]] || continue
  acc_note "== ${name}"
  if (( i != first )); then
    if ! admin PUT "/v1/templates/${name}" \
        "{\"backend\": \"firecracker\", \"rootfs\": {\"path\": \"${manifests[$i]}\"}, \"mounts\": []}" \
        > "${report_dir}/${name}.register.json" 2>> "${report_dir}/cli.log"; then
      acc_fail "${name}: the admin route refused the registration: $(head -c 300 "${report_dir}/${name}.register.json")"
      continue
    fi
    acc_pass "${name}: registered through the admin route"
  fi

  started=$(acc_now_ms)
  id=$(tenant create --template "${name}" "${shape[@]}" -o json 2>> "${report_dir}/cli.log" \
    | tee "${report_dir}/${name}.create.json" | sandbox_ids | head -n 1)
  if [[ -z "${id}" ]]; then
    acc_fail "${name}: Android did not boot"
    continue
  fi
  acc_pass "${name}: ${id} booted and was ready in $(($(acc_now_ms) - started)) ms (one reading)"
  acc_note "${name}: Android $(android "${id}" 'getprop ro.build.version.release' | last_line)"
  acc_expect "${name}: the guest's root" "overlay overlay" \
    "$(guest "${id}" cat /proc/self/mounts | awk '$2 == "/" { line = $1 " " $3 } END { print line }')"
  record=$(guest "${id}" cat /run/agentrun-agent/android-init.pid | last_line)
  placed=$(guest "${id}" cat "/proc/${record%% *}/cgroup" | last_line)
  if [[ "${placed}" == 0::/user || "${placed}" == 0::/user/* ]]; then
    acc_pass "${name}: Android's init is in the agent's workload cgroup (${placed})"
  else
    acc_fail "${name}: Android's init is outside the workload cgroup: ${placed:-unread}"
  fi
  android_answers "${name}" "${id}" "after its boot"
  android_egress "${name}" "${id}" "after its boot"
  android_browser "${name}" "${id}"

  refused "${name}: a pause without the memory is refused" "does not support disk snapshots" \
    tenant pause "${id}" --kind filesystem-only
  refused "${name}: an environment is refused" "does not support a sandbox environment" \
    tenant create --template "${name}" "${shape[@]}" --env A=b

  succeeds "${name}: paused" tenant pause "${id}"
  succeeds "${name}: resumed" tenant resume "${id}"
  android_answers "${name}" "${id}" "after a resume"
  child=$(fork "${id}" 2>> "${report_dir}/cli.log" | tee -a "${report_dir}/cli.log" | sandbox_ids | grep -vxF "${id}" | head -n 1)
  if [[ -n "${child}" ]]; then
    acc_pass "${name}: forked ${child}"
    android_answers "${name}" "${child}" "in a fork"
    succeeds "${name}: the fork is deleted" tenant delete "${child}"
  else
    acc_fail "${name}: a running Android was not forked"
  fi
  succeeds "${name}: deleted" tenant delete "${id}"

  started=$(acc_now_ms)
  if ! admin POST "/v1/templates/${name}/startup" "{\"vcpus\": 2, \"mem_mib\": ${mem_mib}}" \
      > "${report_dir}/${name}.startup.json" 2>> "${report_dir}/cli.log"; then
    acc_fail "${name}: no startup snapshot was taken: $(head -c 300 "${report_dir}/${name}.startup.json")"
    continue
  fi
  acc_pass "${name}: a startup snapshot is taken after Android's boot, in $(($(acc_now_ms) - started)) ms (one reading)"
  for ((round = 1; round <= restores; round++)); do
    started=$(acc_now_ms)
    id=$(tenant create --template "${name}" --startup -o json 2>> "${report_dir}/cli.log" \
      | tee "${report_dir}/${name}.restore-${round}.json" | sandbox_ids | head -n 1)
    if [[ -z "${id}" ]]; then
      acc_fail "${name}: restore ${round} of the startup snapshot"
      break
    fi
    acc_pass "${name}: ${id} restored from the startup snapshot in $(($(acc_now_ms) - started)) ms (one reading)"
    if ((round == restores)); then
      android_answers "${name}" "${id}" "after a restore"
      android_egress "${name}" "${id}" "after a restore"
    fi
    succeeds "${name}: restore ${round} is deleted" tenant delete "${id}"
  done
done
