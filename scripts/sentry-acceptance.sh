#!/usr/bin/env bash
# A guest whose tenant lives in the sentry, through the node's API alone.
#
# The node's one template declares a start that runs in the sentry, so each of its guests boots
# with the switcher on and its tools drive's sentry; there is no create flag for it. The drill
# proves that a command runs inside the sentry and sees nothing outside it, what the tenant's
# tree holds, a tenant with no root and a tenant's range of ids (each with its option), an OOM
# kill ended alone, a pause and a resume, and a startup snapshot restored still in the sentry.
# With --cloud-hypervisor the same runs on that backend, with no stock, and ends by finding no VMM
# and no run directory left.
#
# This is the node's sentry confinement drill, not the regression of QEMU guests the sentry's own
# gate needs: that gate's tooling is its own project.
#
# Every step is a PASS or FAIL line of <report>/summary.txt and the last line is its RESULT. A
# failed step never stops the run; only a missing precondition does. Steps a client of this tree
# cannot ask for stay in place and are counted as unported.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 1
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh
# shellcheck source=scripts/acceptance-env.sh
source scripts/acceptance-env.sh

usage() {
  cat >&2 <<'EOF'
usage: scripts/sentry-acceptance.sh --image FILE --mount DIR [options]

  --image FILE                 scratch filesystem image to create; must not exist
  --mount DIR                  where it is mounted; absent or empty, at most 46 bytes
  --firecracker BINARY         the prepared current-source Firecracker ($AGENTRUN_FIRECRACKER)
  --cloud-hypervisor BINARY    run on Cloud Hypervisor instead: a binary install-cloud-hypervisor-build.sh
                               published from this tree; needs --kernel naming that recipe's bzImage
  --kernel VMLINUX             the prepared guest kernel ($AGENTRUN_KERNEL)
  --tools IMAGE                tools drive, with IMAGE.manifest beside it ($AGENTRUN_TOOLS)
  --rootfs IMAGE               template image: a plain ext4 image that carries no agent ($AGENTRUN_ROOTFS)
  --probe-v4 HOST:PORT         a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V4)
  --probe-v6 [ADDR]:PORT       a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V6)
  --dns-resolver ADDR:PORT     a resolver reachable over UDP and TCP ($AGENTRUN_DNS_RESOLVER)
  --size SIZE                  scratch filesystem size (8G)
  --port-base PORT             first of three loopback ports (2730 + 1000 x the slot)
  --report-dir DIR             summary, logs and configuration (mktemp -d /tmp/sentry-acceptance.XXXXXX)
  --no-build                   use the release binaries as they are

The sentry's options (each off unless named):
  --cpu-mitigations            the guest keeps its kernel's CPU mitigations
  --branch-barrier             the indirect branch barrier; implies --cpu-mitigations
  --user-namespace             the tenant gets a range of ids of its own
  --no-landlock-file-rules     no Landlock file rules
  --no-tenant-root             the tenant has no root: one user, no capability
  --kstack-offset              randomize the kernel stack offset
  --init-on-alloc              zero memory on allocation
  --close-sockets              no multicast, urgent data, choice of the congestion control or
                               receive time of a socket
  --network-namespaces N       the most network namespaces at once, 0 to 64
EOF
  exit 2
}

image=""
mount_dir=""
firecracker="${AGENTRUN_FIRECRACKER:-}"
cloud_hypervisor=""
kernel="${AGENTRUN_KERNEL:-}"
kernel_named=0
tools="${AGENTRUN_TOOLS:-}"
rootfs="${AGENTRUN_ROOTFS:-}"
probe_v4="${AGENTRUN_PROBE_V4:-}"
probe_v6="${AGENTRUN_PROBE_V6:-}"
dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
size="8G"
port_base=""
report_dir=""
build=1
cpu_mitigations=false
branch_barrier=false
user_namespace=false
landlock_file_rules=true
tenant_root=true
kstack_offset=false
init_on_alloc=false
open_sockets=true
network_namespaces=64

while (( $# > 0 )); do
  case "$1" in
    --image) (( $# >= 2 )) || usage; image="$2"; shift 2 ;;
    --mount) (( $# >= 2 )) || usage; mount_dir="$2"; shift 2 ;;
    --firecracker) (( $# >= 2 )) || usage; firecracker="$2"; shift 2 ;;
    --cloud-hypervisor) (( $# >= 2 )) || usage; cloud_hypervisor="$2"; shift 2 ;;
    --kernel) (( $# >= 2 )) || usage; kernel="$2"; kernel_named=1; shift 2 ;;
    --tools) (( $# >= 2 )) || usage; tools="$2"; shift 2 ;;
    --rootfs) (( $# >= 2 )) || usage; rootfs="$2"; shift 2 ;;
    --probe-v4) (( $# >= 2 )) || usage; probe_v4="$2"; shift 2 ;;
    --probe-v6) (( $# >= 2 )) || usage; probe_v6="$2"; shift 2 ;;
    --dns-resolver) (( $# >= 2 )) || usage; dns_resolver="$2"; shift 2 ;;
    --size) (( $# >= 2 )) || usage; size="$2"; shift 2 ;;
    --port-base) (( $# >= 2 )) || usage; port_base="$2"; shift 2 ;;
    --report-dir) (( $# >= 2 )) || usage; report_dir="$2"; shift 2 ;;
    --no-build) build=0; shift ;;
    --cpu-mitigations) cpu_mitigations=true; shift ;;
    # The barrier needs the mitigations.
    --branch-barrier) branch_barrier=true; cpu_mitigations=true; shift ;;
    --user-namespace) user_namespace=true; shift ;;
    --no-landlock-file-rules) landlock_file_rules=false; shift ;;
    --no-tenant-root) tenant_root=false; shift ;;
    --kstack-offset) kstack_offset=true; shift ;;
    --init-on-alloc) init_on_alloc=true; shift ;;
    --close-sockets) open_sockets=false; shift ;;
    --network-namespaces) (( $# >= 2 )) || usage; network_namespaces="$2"; shift 2 ;;
    *) usage ;;
  esac
done
# The runtime profile's kernel is Firecracker's recipe, which Cloud Hypervisor cannot boot:
# refuse the combination here rather than at the first create.
if [[ -n "${cloud_hypervisor}" ]] && (( ! kernel_named )); then
  printf 'sentry-acceptance: --cloud-hypervisor needs --kernel naming its recipe'"'"'s bzImage\n' >&2
  usage
fi

# One plane of the host, before anything else touches it; the ports move with the slot.
acc_slot_claim 1 || acc_die "no plane of this host could be claimed"
[[ -n "${port_base}" ]] || port_base="$(acc_slot_port 2730)"

for value in "${image}" "${mount_dir}" "${kernel}" "${tools}" "${rootfs}" \
  "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  [[ -n "${value}" ]] || usage
done
[[ -n "${cloud_hypervisor}" || -n "${firecracker}" ]] || usage
[[ "${port_base}" =~ ^[0-9]+$ ]] && (( 10#${port_base} > 0 && 10#${port_base} + 2 < 65536 )) || usage
port_base=$(( 10#${port_base} ))
acc_args_checked

[[ -n "${report_dir}" ]] || report_dir="$(mktemp -d /tmp/sentry-acceptance.XXXXXX)"
acc_report_init "${report_dir}"
report_dir="${ACC_REPORT_DIR}"

node_port="${port_base}"
ingress_port=$(( port_base + 1 ))
transport_port=$(( port_base + 2 ))
endpoint="http://127.0.0.1:${node_port}"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"
SENTRY_VERSION="Linux version 6.18.0-sentry (sentry) #1 SMP"

acc_require_host curl openssl python3 fuser ss mount df
if [[ -n "${cloud_hypervisor}" ]]; then
  acc_require_cloud_hypervisor "${cloud_hypervisor}" "${kernel}" \
    || acc_die "the Cloud Hypervisor and kernel pair is not one this tree published"
  vmm_binary="${ACC_CLOUD_HYPERVISOR:-${cloud_hypervisor}}"
  kernel="${ACC_CLOUD_HYPERVISOR_KERNEL:-${kernel}}"
  backend=cloud-hv
else
  acc_require_agentrun_runtime "${firecracker}" "${kernel}" || acc_die "the Firecracker and kernel pair is not this tree's"
  vmm_binary="${ACC_FIRECRACKER:-${firecracker}}"
  kernel="${ACC_KERNEL:-${kernel}}"
  backend=firecracker
fi
acc_require_file "--tools" "${tools}"
acc_require_file "--rootfs" "${rootfs}"
acc_require_socket_fit "${mount_dir}"

for port in "${node_port}" "${ingress_port}" "${transport_port}"; do
  acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
done
for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  acc_reachable "${target}" || acc_die "${target} is not reachable; creates would be refused"
done

# The last lines of a log, as plain text.
nf_tail() { # <log> <lines>
  acc_log_plain "$1" 2>/dev/null | tail -n "$2" | tr '\n' ' '
}

if (( build )); then
  if ! cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-cli \
    > "${report_dir}/build.log" 2>&1; then
    acc_die "release build failed: $(tail -n 3 "${report_dir}/build.log" | tr '\n' ' ')"
  fi
fi

# The supervised commands' execs, each of which answers its command's first end.
supervised_execs=()
teardown() {
  local pid
  for pid in ${supervised_execs[@]+"${supervised_execs[@]}"}; do
    kill "${pid}" 2>/dev/null
    wait "${pid}" 2>/dev/null
  done
  acc_stop_checked node
  acc_kill_on_scratch "${vmm_binary}"
  acc_close_backings "${mount_dir}/run"
  acc_stop_checked node-remote
  acc_stop_checked node-net
  [[ -d "${mount_dir}/config" ]] && cp -r "${mount_dir}/config" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${vmm_binary}"
  acc_cgroup_tree_destroy "${report_dir}/node.log"
  acc_native_net_destroy "${report_dir}/node.log"
  acc_result "sentry acceptance" "${report_dir}"
  exit $?
}

# A run that dies before it made the scratch has nothing to tear down.
acc_scratch_create "${image}" "${mount_dir}" "${size}" || acc_die "cannot make the scratch filesystem ${image} at ${mount_dir}"
trap teardown EXIT
# Every path the node file names is absolute: the scratch as it was mounted.
mount_dir="${ACC_SCRATCH_MOUNT}"
secrets="${mount_dir}/secrets"
config_dir="${mount_dir}/config"
node_toml="${config_dir}/node.toml"
data_dir="${mount_dir}/node"

mkdir -p "${mount_dir}/node" "${mount_dir}/artifacts" "${secrets}" "${config_dir}"
chmod 0700 "${secrets}"

# The runtime profile's AGENTRUN_CONFIG names another deployment's node.
if ! env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR="${mount_dir}/node" \
  AGENTRUN_ARTIFACT_ROOT="${mount_dir}/artifacts" scripts/doctor.sh > "${report_dir}/doctor.log" 2>&1; then
  acc_die "scripts/doctor.sh failed: $(grep -E '^FAIL' "${report_dir}/doctor.log" | tr '\n' ' ')"
fi

cp --reflink=auto "${rootfs}" "${mount_dir}/rootfs.ext4" && chmod 0444 "${mount_dir}/rootfs.ext4" \
  || acc_die "cannot copy ${rootfs} onto the scratch"
acc_stage_tools "${tools}" "${mount_dir}" || acc_die "cannot stage the tools drive ${tools}"
tools="${ACC_TOOLS:-${tools}}"
for name in admin-token control-token tenant-token ingress-forwarding-key; do
  acc_secret "${secrets}/${name}"
done
cp deploy/deny.always.example "${config_dir}/deny.always"

# The shipped example names a production host: a TLS identity, its disks as volumes, a host
# reserve larger than a scratch, its own paths and addresses. A drill's node serves cleartext on
# loopback and keeps everything it writes on its scratch.
nf_fit_node_file() { # <node file>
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

# Appends an empty table the example leaves commented out, so a key of it can be set.
nf_table() { # <file> <table>
  grep -qxF "[$2]" "$1" || printf '\n[%s]\n' "$2" >> "$1"
}

cp deploy/agentrund.example.toml "${node_toml}"
nf_fit_node_file "${node_toml}"
acc_node_dirs "${node_toml}" "${data_dir}"
acc_toml_set "${node_toml}" node run_dir "\"${mount_dir}/run\""
acc_toml_set "${node_toml}" api listen "\"127.0.0.1:${node_port}\""
if [[ "${backend}" == cloud-hv ]]; then
  acc_toml_set "${node_toml}" vmm backend '"cloud-hv"'
  nf_table "${node_toml}" vmm.cloud_hv
  acc_toml_set "${node_toml}" vmm.cloud_hv binary "\"$(readlink -f "${vmm_binary}")\""
  acc_toml_set "${node_toml}" vmm.cloud_hv kernel "\"$(readlink -f "${kernel}")\""
  acc_toml_set "${node_toml}" vmm.cloud_hv boot_args \
    '"console=off reboot=k panic=1 i8042.dumbkbd no_timer_check noreplace-smp raid=noautodetect audit=0 quiet"'
  # No stock: the drill ends by finding no VMM and no run directory left.
  acc_toml_set "${node_toml}" pool.process low_watermark 0
  acc_toml_set "${node_toml}" pool.process high_watermark 0
  acc_toml_set "${node_toml}" snapshot mode '"full"'
else
  acc_toml_set "${node_toml}" vmm.firecracker binary "\"$(readlink -f "${vmm_binary}")\""
  acc_toml_set "${node_toml}" vmm.firecracker kernel "\"$(readlink -f "${kernel}")\""
fi
acc_toml_set "${node_toml}" vmm tools_drive "\"$(readlink -f "${tools}")\""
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
if [[ "${backend}" == cloud-hv ]]; then
  ACC_TEMPLATE_BACKEND=cloud-hv acc_overlay_template "${node_toml}" acceptance "${mount_dir}/rootfs.ext4" \
    "${mount_dir}" "${bin}" || acc_die "cannot make the acceptance overlay template"
else
  acc_overlay_template "${node_toml}" acceptance "${mount_dir}/rootfs.ext4" "${mount_dir}" "${bin}" \
    || acc_die "cannot make the acceptance overlay template"
fi
# An ordinary user of whatever image the run was given.
image_user="$(debugfs -R 'cat /etc/passwd' "${mount_dir}/rootfs.ext4" 2>/dev/null \
  | awk -F: '$1 == "ubuntu" { named = $1 } $3 >= 100 && $3 < 65534 && !first { first = $1 }
      END { print named ? named : first }')"
[[ -n "${image_user}" ]] || acc_die "${rootfs} lists no ordinary user"
# The start alone puts every guest of the template in the sentry.
if [[ "${tenant_root}" == true ]]; then start_user=root; else start_user="${image_user}"; fi
cat >> "${node_toml}" <<EOF

[template.artifacts.acceptance.start]
argv = ["/bin/sleep", "infinity"]
env = {}
cwd = "/"
user = "${start_user}"
sentry = true
sentry_options = { cpu_mitigations = ${cpu_mitigations}, indirect_branch_barrier = ${branch_barrier}, user_namespace = ${user_namespace}, landlock_file_rules = ${landlock_file_rules}, tenant_root = ${tenant_root}, randomize_kstack_offset = ${kstack_offset}, init_on_alloc = ${init_on_alloc}, multicast = ${open_sockets}, urgent_data = ${open_sockets}, congestion_control = ${open_sockets}, socket_timestamps = ${open_sockets}, network_namespaces_max = ${network_namespaces} }

[template.artifacts.acceptance.start.readiness]
period_ms = 200
timeout_secs = 60
probe = { kind = "exec", argv = ["true"] }
EOF
acc_toml_valid "${node_toml}" || acc_die "the node file does not parse"
if ! "${bin}/agentrund" --config "${node_toml}" --check > "${report_dir}/check.log" 2>&1; then
  acc_die "agentrund refuses the configuration: $(tail -n 2 "${report_dir}/check.log" | tr '\n' ' ')"
fi

acc_start_remote node "${report_dir}/remote.log" "${bin}/agentrund" "${node_toml}"
acc_wait_remote "${mount_dir}/run" node-remote 120 \
  || acc_die "the remote process does not serve: $(nf_tail "${report_dir}/remote.log" 3)"
acc_start_net node "${report_dir}/net.log" "${bin}/agentrund" "${node_toml}"
acc_wait_net "${mount_dir}/run" node-net 60 \
  || acc_die "the network process does not listen: $(nf_tail "${report_dir}/net.log" 3)"
acc_start_node node "${report_dir}/node.log" env RUST_LOG="agentrun=info,warn" \
  "${bin}/agentrund" --config "${node_toml}"
acc_wait_port "${node_port}" node 240 \
  || acc_die "the node does not listen on ${node_port}: $(nf_tail "${report_dir}/node.log" 3)"
# Listening is not serving: the first step creates at once.
acc_wait_ready "${node_port}" node 240 \
  || acc_die "the node is not ready: $(nf_tail "${report_dir}/node.log" 3)"
acc_wait_templates "${report_dir}/node.log" \
  || acc_die "the node does not hold its template"

cli() { # <token-file> <arguments...>
  local token="$1"; shift
  "${bin}/agentrun" --endpoint "${endpoint}" --token-file "${token}" "$@"
}
# Every tenant command is one of the CLI's sandbox group.
tenant() { cli "${secrets}/tenant-token" sandbox "$@"; }
# The node's own template routes, as the admin credential: the CLI's template commands speak to
# an API server's routes, which a standalone node does not serve.
admin() { # <method> <path> [JSON body]
  curl -sS --fail-with-body -X "$1" -H "Authorization: Bearer $(cat "${secrets}/admin-token")" \
    -H "content-type: application/json" ${3:+--data "$3"} "${endpoint}$2"
}
sandbox_id() { grep -oE "ar1-[0-9a-z]{8}-[0-9a-z]{25}-[0-9a-z]{8}" | head -1; }
succeeds() { # <description> <command...>
  local description="$1"; shift
  if "$@" >> "${report_dir}/cli.log" 2>&1; then acc_pass "${description}"; else acc_fail "${description}"; fi
}

# A guest's VMM from the owner manifest its driver published: its pid.
vmm_pid() { # <sandbox-id>
  python3 - "$1" "${data_dir}/vms" <<'PY'
import glob
import json
import os
import sys

wanted, root = sys.argv[1], sys.argv[2]
for path in sorted(glob.glob(os.path.join(root, "*", "owner.json"))):
    try:
        with open(path, encoding="utf-8") as handle:
            owner = json.load(handle)
    except (OSError, ValueError):
        continue
    if (owner.get("owner_lease") or {}).get("sandbox_id") == wanted:
        print(owner.get("pid"))
        break
PY
}

# A create; the new sandbox's ID in ${created}, empty when it was refused. Each VMM's pid is
# kept, so the end can find none left.
created=""
vmm_pids=()
create() { # <what> <create arguments...>
  local what="$1" out pid; shift
  out="$(tenant create "$@" 2>&1)"
  printf '%s\n' "${out}" >> "${report_dir}/cli.log"
  created="$(sandbox_id <<< "${out}")"
  if [[ -n "${created}" ]]; then
    acc_pass "${what}: ${created}"
    pid="$(vmm_pid "${created}")"
    [[ "${pid}" =~ ^[0-9]+$ ]] && vmm_pids+=("${pid}")
  else
    acc_fail "${what}: $(tail -n 1 <<< "${out}")"
  fi
}

# The exec's user: the start's by default, which with no tenant root must be named.
if [[ "${tenant_root}" == true ]]; then run_as=(); else run_as=(--user "${image_user}"); fi
# A script in the tenant's tree, as the start's user; its standard error goes to cli.log.
sx() { # <sandbox-id> <shell script>
  tenant exec ${run_as[@]+"${run_as[@]}"} "$1" -- sh -c "$2" 2>> "${report_dir}/cli.log"
}
# The same, as a user the caller names.
sx_as() { # <user> <sandbox-id> <shell script>
  tenant exec --user "$1" "$2" -- sh -c "$3" 2>> "${report_dir}/cli.log"
}

# The node's internal routes, as the control credential.
control_read() { # <path>
  curl -sS --fail-with-body -H "Authorization: Bearer $(cat "${secrets}/control-token")" \
    "${endpoint}$1" 2>> "${report_dir}/cli.log"
}
sandbox_usage() { control_read "/internal/v1/sandboxes/$1/usage?tenant_id=accept01"; }
sandbox_diagnostics() { control_read "/internal/v1/sandboxes/$1/diagnostics?tenant_id=accept01"; }

# One value of the JSON document on standard input, by a Python expression over it (`j`): a
# missing field prints `absent`; booleans print True and False.
pick() { # <expression>
  python3 -c '
import json
import sys

try:
    j = json.load(sys.stdin)
except ValueError:
    print("absent")
    sys.exit(0)
try:
    print(eval(sys.argv[1], {"j": j}))
except (KeyError, IndexError, TypeError, StopIteration):
    print("absent")
' "$1"
}

# The kernel the guest's commands see is the sentry's. A guest whose sentry did not start says
# why in the agent's diagnosis, which holds the sentry's last log lines: on a mismatch it is
# saved, so a failed sentry boot is not a bare string mismatch.
diagnosed=0
expect_sentry() { # <what> <sandbox-id>
  local version
  version="$(sx "$2" 'cat /proc/version')"
  if [[ "${version}" == "${SENTRY_VERSION}" ]]; then
    acc_pass "$1: the guest runs the sentry (${version})"
  else
    diagnosed=$(( diagnosed + 1 ))
    sandbox_diagnostics "$2" > "${report_dir}/sentry-diagnostics-${diagnosed}.json"
    acc_fail "$1: /proc/version reads '${version}', not the sentry's; the diagnosis is sentry-diagnostics-${diagnosed}.json"
  fi
}

# The bystander's processes, matched exactly: a flaky command's `sleep 1` runs a second in each
# of its restart delays, so a count of every sleep would compare two moments that only sometimes
# held it.
running() { # <sandbox-id>
  sx "$1" 'for p in /proc/[0-9]*; do tr "\0" " " < "$p/cmdline" 2>/dev/null; echo; done | grep -cE "^([^ ]*/)?sleep 800 $"'
}

# How often the guest started a supervised command again; `absent` where the usage names it not.
restarts_of() { # <sandbox-id> <name>
  sandbox_usage "$1" \
    | pick "[e[\"restarts\"] for e in j[\"guest\"][\"supervised\"] if e[\"name\"] == \"$2\"][0]"
}
await_restarts() { # <sandbox-id> <name> <at least> <seconds>
  local restarts deadline
  deadline=$(( $(acc_now_ms) + $4 * 1000 ))
  while :; do
    restarts="$(restarts_of "$1" "$2")"
    [[ "${restarts}" =~ ^[0-9]+$ ]] && (( restarts >= $3 )) && return 0
    (( $(acc_now_ms) >= deadline )) && return 1
    sleep 0.5
  done
}
start_supervised() { # <sandbox-id> <name> <shell script>
  tenant exec ${run_as[@]+"${run_as[@]}"} --name "$2" --restart on-failure "$1" -- sh -c "$3" \
    >> "${report_dir}/cli.log" 2>&1 &
  supervised_execs+=("$!")
  if await_restarts "$1" "$2" 0 15; then
    acc_pass "start $2, supervised with restart on-failure"
  else
    acc_fail "start $2, supervised with restart on-failure: the usage names it not"
  fi
}

# Python programs the commands run.
http_self_py='
import http.server
import threading
import urllib.request


class Answer(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"ok")

    def log_message(self, *args):
        pass


server = http.server.HTTPServer(("127.0.0.1", 0), Answer)
threading.Thread(target=server.serve_forever, daemon=True).start()
print(urllib.request.urlopen("http://127.0.0.1:%d/" % server.server_address[1], timeout=10).status)
server.shutdown()
'
accept_unlistened_py='
import socket

listener = socket.socket()
try:
    listener.accept()
    print("accepted")
except OSError as error:
    print(error.errno)
'
rare_py='
import socket


def said(call, *args):
    try:
        call(*args)
        return 0
    except OSError as error:
        return error.errno


group = socket.inet_aton("224.0.0.251")
here = socket.inet_aton("127.0.0.1")
datagram = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
datagram.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_IF, here)
listener = socket.create_server(("127.0.0.1", 0))
stream = socket.create_connection(listener.getsockname())
TCP_CONGESTION, SO_TIMESTAMP = 13, 29
has = stream.getsockopt(socket.IPPROTO_TCP, TCP_CONGESTION, 16).rstrip(b"\0")
other = b"cubic" if has == b"reno" else b"reno"
print(
    said(datagram.setsockopt, socket.IPPROTO_IP, socket.IP_ADD_MEMBERSHIP, group + here),
    said(datagram.sendto, b"x", ("224.0.0.251", 9)),
    said(stream.send, b"x", socket.MSG_OOB),
    said(stream.setsockopt, socket.IPPROTO_TCP, TCP_CONGESTION, other),
    said(datagram.setsockopt, socket.SOL_SOCKET, SO_TIMESTAMP, 1),
)
'
pty_py='
import os
import pty

pid, fd = pty.fork()
if pid == 0:
    # Written straight: Python buffers what it prints where it started with a pipe as its output.
    os.write(1, os.ttyname(0).encode())
    os._exit(0)
print(os.read(fd, 100).decode().strip())
os.waitpid(pid, 0)
'
pool_py='
import multiprocessing

with multiprocessing.Pool(2) as pool:
    print(str(pool.map(abs, [-1, -2])).replace(" ", ""))
'
bind_80_py='
import socket

held = socket.socket()
try:
    held.bind(("127.0.0.1", 80))
    print("bound")
except OSError as error:
    print(error.errno)
'
icmp_py='
import socket

socket.socket(socket.AF_INET, socket.SOCK_DGRAM, socket.IPPROTO_ICMP)
print("made")
'

# ---------------------------------------------------------------------------------------------
create "a boot of the sentry template" --template acceptance --vcpus 1 --mem-mib 1024
id="${created}"

acc_note "1. a guest built with the sentry"
expect_sentry "a booted guest" "${id}"
if [[ "${cpu_mitigations}" == true ]]; then mitigations=kept; else mitigations=off; fi
spectre="$(sx "${id}" 'cat /sys/devices/system/cpu/vulnerabilities/spectre_v2 2>/dev/null || echo absent')"
# A CPU that needs no mitigation tells neither setting apart.
case "${spectre}" in
  Mitigation*) seen=kept ;;
  "Not affected") seen="${mitigations}" ;;
  *) seen=off ;;
esac
acc_expect "the guest's CPU mitigations (spectre_v2: ${spectre})" "${mitigations}" "${seen}"
# A command sees no process outside the sentry.
acc_expect "processes named agentrun-agent, agentrun-sentry or kthreadd" 0 "$(sx "${id}" \
  'n=0; for p in /proc/[0-9]*; do case "$(cat "$p/comm" 2>/dev/null)" in agentrun-agent|agentrun-sentry|kthreadd) n=$((n + 1));; esac; done; echo "$n"')"

acc_note "2. what runs inside it"
acc_expect "a command runs as the start's user" "${start_user}" "$(sx "${id}" 'id -un')"
acc_expect "a command runs as a user of the image" "${image_user}" \
  "$(sx_as "${image_user}" "${id}" 'id -un')"
tenant exec ${run_as[@]+"${run_as[@]}"} "${id}" -- sh -c 'exit 7' >> "${report_dir}/cli.log" 2>&1
acc_expect "an exit code is carried through" 7 "$?"
tenant exec ${run_as[@]+"${run_as[@]}"} "${id}" -- sh -c 'sh -c "kill -9 \$\$"; exit $?' >> "${report_dir}/cli.log" 2>&1
acc_expect "a child's signal is carried through" 137 "$?"
acc_expect "a 100,000-line pipe" 100000 "$(sx "${id}" 'seq 100000 | wc -l | tr -d " "')"
# The drive's busybox has only the applets the guest's init runs.
acc_expect "busybox from the tools drive" busybox \
  "$(sx "${id}" 'echo busybox | /run/agentrun-tools/bin/busybox cat')"
acc_expect "python3 runs" 42 "$(sx "${id}" "python3 -c 'print(6*7)'")"
acc_expect "multiprocessing.Pool(2).map" "[1,2]" \
  "$(tenant exec ${run_as[@]+"${run_as[@]}"} "${id}" -- python3 -c "${pool_py}" 2>> "${report_dir}/cli.log")"
acc_expect "a rename, read back" moved \
  "$(sx "${id}" 'cd /tmp && echo moved > rename-a && mv rename-a rename-b && cat rename-b && rm -f rename-b')"
acc_expect "sync and sync -f" synced "$(sx "${id}" 'sync && sync -f / && echo synced')"
acc_expect "a loopback HTTP server answers itself" 200 \
  "$(tenant exec ${run_as[@]+"${run_as[@]}"} "${id}" -- python3 -c "${http_self_py}" 2>> "${report_dir}/cli.log")"
acc_expect "accept() on a socket that does not listen fails with errno" 22 \
  "$(tenant exec ${run_as[@]+"${run_as[@]}"} "${id}" -- python3 -c "${accept_unlistened_py}" 2>> "${report_dir}/cli.log")"
# ENODEV, ENETUNREACH, EOPNOTSUPP, ENOENT and ENOPROTOOPT where the start closes them.
if [[ "${open_sockets}" == true ]]; then rare="0 0 0 0 0"; else rare="19 101 95 2 92"; fi
acc_expect "a group's join, a send to it, urgent data, another congestion control and the receive time" "${rare}" \
  "$(tenant exec ${run_as[@]+"${run_as[@]}"} "${id}" -- python3 -c "${rare_py}" 2>> "${report_dir}/cli.log")"
if (( network_namespaces > 0 )); then namespace=made; else namespace="Invalid argument"; fi
acc_expect "a network namespace of a user's own" "${namespace}" \
  "$(sx "${id}" 'unshare -U -n echo made 2>&1 | grep -oE "made|[^:]*$" | sed "s/^ //"')"
acc_expect "pty.fork() gives" /dev/pts/0 \
  "$(tenant exec ${run_as[@]+"${run_as[@]}"} "${id}" -- python3 -c "${pty_py}" 2>> "${report_dir}/cli.log")"

acc_note "3. the tenant's tree: one directory of the guest's root"
acc_expect "the guest's own names under /run" none "$(sx "${id}" \
  'found=""; for p in /run/agentrun-storage /run/agentrun-sentry /run/agentrun-tenant /run/agentrun-agent/workspaces; do if [ -e "$p" ] || [ -L "$p" ]; then found="$found $p"; fi; done; echo "${found:-none}"')"
# What the agent publishes there, and no more.
acc_expect "ls /run/agentrun-agent" machine-id "$(sx "${id}" 'echo $(ls /run/agentrun-agent)')"
acc_expect "/etc/machine-id reads through its link" 33 "$(sx "${id}" 'wc -c < /etc/machine-id | tr -d " "')"
# The tree's /run is root's: with no root, only /tmp and /dev/shm take a file.
if [[ "${tenant_root}" == true ]]; then writable="/tmp /run /dev/shm"; else writable="/tmp /dev/shm"; fi
for directory in ${writable}; do
  acc_expect "${directory} takes a file" yes "$(sx "${id}" \
    "echo probe > ${directory}/acceptance-probe && rm -f ${directory}/acceptance-probe && echo yes || echo no")"
done
acc_expect "/tmp is on the filesystem of its root" same \
  "$(sx "${id}" 'if [ "$(stat -f -c %t /tmp)" = "$(stat -f -c %t /)" ]; then echo same; else echo different; fi')"
acc_expect "/tmp's mode" 1777 "$(sx "${id}" 'stat -c %a /tmp')"
# Sizes come from statfs inside the tenant's tree, not from df: its /run is a tmpfs of its own
# that binds the tools drive and /run/agentrun-agent.
acc_expect "/run is a tmpfs of 65536 KiB" "tmpfs 65536" \
  "$(sx "${id}" 'set -- $(stat -f -c "%T %b %S" /run); echo "$1 $(( $2 * $3 / 1024 ))"')"
read -r shm_kib mem_kib <<< "$(sx "${id}" \
  'set -- $(stat -f -c "%b %S" /dev/shm); echo "$(( $1 * $2 / 1024 )) $(sed -n "s/^MemTotal: *\([0-9]*\) kB$/\1/p" /proc/meminfo)"')"
if [[ "${shm_kib:-}" =~ ^[0-9]+$ && "${mem_kib:-}" =~ ^[0-9]+$ ]] \
  && (( shm_kib - mem_kib / 4 <= 4 && mem_kib / 4 - shm_kib <= 4 )); then
  acc_pass "/dev/shm is a quarter of MemTotal (${shm_kib} KiB of ${mem_kib} KiB)"
else
  acc_fail "/dev/shm is '${shm_kib:-}' KiB, not a quarter of MemTotal '${mem_kib:-}' KiB within 4 KiB"
fi
acc_expect "/etc/resolv.conf is a real file" file \
  "$(sx "${id}" 'if [ -L /etc/resolv.conf ]; then echo symlink; elif [ -f /etc/resolv.conf ]; then echo file; else echo absent; fi')"
if [[ "${tenant_root}" == true ]]; then
  acc_expect "the published environment is a file of the tenant's /run" "# agentrun-environment-v1 600 0" \
    "$(sx "${id}" 'f=/run/agentrun/environment.env; echo "$(head -n 1 $f) $(stat -c "%a %u" $f)"')"
  acc_expect "the tenant cannot change the published environment" refused \
    "$(sx "${id}" '(echo >> /run/agentrun/environment.env) 2>/dev/null && echo written || echo refused')"
  acc_expect "a launcher starts a command with the published environment" started \
    "$(sx "${id}" '/run/agentrun-tools/bin/agentrun-agent --env-exec -- /bin/echo started')"
fi

if [[ "${tenant_root}" == false ]]; then
  acc_note "4. the tenant with no root"
  acc_expect "CapPrm CapEff CapBnd NoNewPrivs of a command" \
    "0000000000000000 0000000000000000 0000000000000000 1" \
    "$(sx "${id}" 'echo $(awk '\''/^(CapPrm|CapEff|CapBnd|NoNewPrivs):/ {print $2}'\'' /proc/self/status)')"
  # An exec that names no user is root's.
  answer="$(tenant exec "${id}" -- id -un 2>&1)"
  status=$?
  printf '%s\n' "${answer}" >> "${report_dir}/cli.log"
  if (( status != 0 )) && grep -q 'no root' <<< "${answer}"; then
    acc_pass "an exec that names no user is refused, saying no root"
  else
    acc_fail "an exec that names no user answered ${status}: $(tail -n 1 <<< "${answer}")"
  fi
  # The sentry has no capability to start another user.
  for user in root nobody; do
    answer="$(tenant exec --user "${user}" "${id}" -- id -un 2>&1)"
    status=$?
    printf '%s\n' "${answer}" >> "${report_dir}/cli.log"
    if (( status != 0 )) && grep -qE 'no root|one user' <<< "${answer}"; then
      acc_pass "an exec as ${user} is refused"
    else
      acc_fail "an exec as ${user} answered ${status}: $(tail -n 1 <<< "${answer}")"
    fi
  done
  acc_expect "the start's user still runs after a refusal" "${image_user}" "$(sx "${id}" 'id -un')"
  acc_expect "a file it writes, and /etc/not-mine" "${image_user} refused" "$(sx "${id}" \
    'touch /tmp/mine && printf "%s " "$(stat -c %U /tmp/mine)"; if touch /etc/not-mine 2>/dev/null; then echo written; else echo refused; fi')"
  if [[ "${user_namespace}" == true ]]; then bind_expected=bound; else bind_expected=13; fi
  acc_expect "bind to 127.0.0.1:80" "${bind_expected}" \
    "$(tenant exec "${run_as[@]}" "${id}" -- python3 -c "${bind_80_py}" 2>> "${report_dir}/cli.log")"
  acc_expect "su -c 'id -un' root gives no identity" "${image_user}" \
    "$(sx "${id}" 'out=$(su -c "id -un" root < /dev/null 2>/dev/null); echo "${out:-$(id -un)}"')"
  # Root of a namespace it makes, and of no file.
  acc_expect "unshare -Ur: its id, and a write to /etc" "0 refused" "$(sx "${id}" \
    'unshare -Ur sh -c '\''printf "%s " "$(id -u)"; if touch /etc/namespace-probe 2>/dev/null; then echo written; else echo refused; fi'\''')"
fi

if [[ "${user_namespace}" == true && "${tenant_root}" == true ]]; then
  acc_note "5. the tenant's range of ids"
  acc_expect "a file the tenant's root makes" "0 0" "$(sx "${id}" 'touch /tmp/root-made && stat -c "%u %g" /tmp/root-made')"
  acc_expect "a file of the image" "0 0" "$(sx "${id}" 'stat -c "%u %g" /etc/passwd')"
  acc_expect "a file a user of the image makes is that user's" "${image_user}" \
    "$(sx_as "${image_user}" "${id}" 'touch /tmp/user-made && stat -c %U /tmp/user-made')"
  acc_expect "chown 1000:1000" 1000:1000 \
    "$(sx "${id}" 'touch /tmp/chowned && chown 1000:1000 /tmp/chowned && stat -c %u:%g /tmp/chowned')"
  # An id above 65535 has no owner of the guest.
  acc_expect "chown 70000" refused "$(sx "${id}" 'if chown 70000 /tmp/chowned 2>/dev/null; then echo chowned; else echo refused; fi')"
  acc_expect "bind to 127.0.0.1:80" bound \
    "$(tenant exec "${id}" -- python3 -c "${bind_80_py}" 2>> "${report_dir}/cli.log")"
  # A network namespace the tenant makes is its range's.
  acc_expect "bind to 127.0.0.1:80 inside unshare -n" bound \
    "$(tenant exec "${id}" -- unshare -n python3 -c "${bind_80_py}" 2>> "${report_dir}/cli.log")"
  acc_expect "an ICMP datagram socket" made \
    "$(tenant exec "${id}" -- python3 -c "${icmp_py}" 2>> "${report_dir}/cli.log")"
  acc_expect "a tmpfs the tenant's root mounts is its own" 0 "$(sx "${id}" \
    'mkdir -p /tmp/own && mount -t tmpfs tmpfs /tmp/own && touch /tmp/own/file && stat -c %u /tmp/own/file; umount /tmp/own 2>/dev/null')"
fi

acc_note "6. confinement and supervision"
# The agent refuses any confinement but the sentry's, and says so.
refuses() { # <step> <exec options...>
  local step="$1" out; shift
  out="$(tenant exec "$@" "${id}" -- true 2>&1)" && { acc_fail "${step}: it ran"; return; }
  printf '%s\n' "${out}" >> "${report_dir}/cli.log"
  if grep -q "runs every process inside its sentry" <<< "${out}"; then
    acc_pass "${step}"
  else
    acc_fail "${step}: $(tail -n 1 <<< "${out}")"
  fi
}
refuses "a hardened command is refused" ${run_as[@]+"${run_as[@]}"} --hardened
refuses "a bubblewrap sandbox is refused" --user "${image_user}" --sandbox
start_supervised "${id}" flaky 'sleep 1; exit 3'
if await_restarts "${id}" flaky 1 60; then
  acc_pass "a failing command is started again"
else
  acc_fail "a failing command is started again: $(restarts_of "${id}" flaky)"
fi
start_supervised "${id}" bystander 'exec sleep 800'
bystanders="$(running "${id}")"
acc_expect "a second command runs beside it" 1 "${bystanders}"

acc_note "7. an OOM kill, a pause, and a startup snapshot"
answer="$(tenant exec -o json ${run_as[@]+"${run_as[@]}"} "${id}" -- sh -c 'exec tail /dev/zero' 2>> "${report_dir}/cli.log")"
status=$?
printf '%s\n' "${answer}" >> "${report_dir}/cli.log"
if (( status != 0 )); then
  acc_pass "tail /dev/zero fails (exit ${status})"
else
  acc_fail "tail /dev/zero exited 0"
fi
acc_expect "the exec reports oom_killed" True "$(pick 'j["oom_killed"]' <<< "${answer}")"
expect_sentry "after the OOM kill" "${id}"
# Inside the sentry the cgroup's kernel reaches it first.
acc_expect "the usage's last kill: process and scope" "tail cgroup" "$(sandbox_usage "${id}" \
  | pick '"%s %s" % (j["guest"]["recent_oom_kills"][-1]["process"], j["guest"]["recent_oom_kills"][-1]["scope"])')"
succeeds "the next exec answers" tenant exec ${run_as[@]+"${run_as[@]}"} "${id}" -- true
acc_expect "the other commands run on" "${bystanders}" "$(running "${id}")"
succeeds "pause ${id}" tenant pause "${id}"
succeeds "resume ${id}" tenant resume "${id}"
expect_sentry "after a resume" "${id}"
acc_expect "what ran before the pause runs after it" "${bystanders}" "$(running "${id}")"
succeeds "the startup snapshot is prepared" admin POST /v1/templates/acceptance/startup
create "a restore of the startup snapshot" --template acceptance --startup
restored="${created}"
expect_sentry "a restored guest" "${restored}"
acc_expect "a command starts in the restored guest" 42 "$(sx "${restored}" "python3 -c 'print(6*7)'")"

for sandbox in "${id}" "${restored}"; do
  [[ -n "${sandbox}" ]] && succeeds "delete ${sandbox}" tenant delete "${sandbox}"
done
if [[ "${backend}" == cloud-hv ]]; then
  # With no stock, nothing of a VMM outlives its sandbox.
  alive=0
  left=0
  for (( i = 0; i < 60; i++ )); do
    alive=0
    for pid in ${vmm_pids[@]+"${vmm_pids[@]}"}; do
      [[ -d "/proc/${pid}" ]] && alive=$(( alive + 1 ))
    done
    left="$(find "${data_dir}/vms" -mindepth 1 -maxdepth 1 2>/dev/null | wc -l)"
    (( alive == 0 && left == 0 )) && break
    sleep 0.5
  done
  acc_expect "VMMs left after the deletes" 0 "${alive}"
  acc_expect "run directories left after the deletes" 0 "${left}"
fi
