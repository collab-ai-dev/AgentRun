#!/usr/bin/env bash
# Spent marks, epoch retirement, a held socket and a changed deny file.
#
# A node hands out one mark for each admission from a finite range and never reuses one inside
# an epoch. This drill gives its node a range of a few marks, so that it is spent in a handful of
# creates, and proves that:
# - spent marks refuse a create as unavailable, retryably, and cut nothing that runs: guests
#   that hold marks keep their network;
# - at the next start the node retires the epoch, begins the next, and gives every running guest
#   a new admission; the guests reach the network again, a create is served, and the host's
#   output gate holds exactly the marks of the live guests;
# - a start while the network process is down retires the epoch all the same (an admission lives
#   in the egress worker of its group, which the control process recovers at its start); the
#   running guests keep their slots, and once the network process is back they reach the network
#   and a create is served;
# - a socket of the epoch that a process holds open fails the retirement's proof: the node
#   serves with the epoch retiring, tries again after a back-off, and finishes once the socket is
#   closed;
# - a start under a changed deny file, which here retires the epoch too, leaves every running
#   guest served, and a guest created once an egress worker of the new file takes executions is
#   refused what the file names.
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
usage: scripts/native-epoch-acceptance.sh --image FILE --mount DIR
    --firecracker BINARY --kernel VMLINUX --tools IMAGE --rootfs IMAGE
    --probe-v4 HOST:PORT --probe-v6 [ADDR]:PORT --dns-resolver ADDR:PORT
    [--allowed-name NAME] [--resolved-name NAME] [--marks-bits N]
    [--size SIZE] [--port-base PORT] [--report-dir DIR] [--no-build]

  --image FILE            scratch filesystem image to create; must not exist
  --mount DIR             where it is mounted; absent or empty, at most 46 bytes
  --firecracker BINARY    the prepared current-source Firecracker ($AGENTRUN_FIRECRACKER)
  --kernel VMLINUX        the prepared guest kernel ($AGENTRUN_KERNEL)
  --tools IMAGE           tools drive, with IMAGE.manifest beside it ($AGENTRUN_TOOLS)
  --rootfs IMAGE          template image: plain ext4, no agent, holding python3 ($AGENTRUN_ROOTFS)
  --probe-v4 HOST:PORT    reachable TCP endpoint for the node's IPv4 probe ($AGENTRUN_PROBE_V4)
  --probe-v6 [ADDR]:PORT  reachable TCP endpoint for the node's IPv6 probe ($AGENTRUN_PROBE_V6)
  --dns-resolver ADDR:PORT  a resolver reachable over UDP and TCP ($AGENTRUN_DNS_RESOLVER)
  --allowed-name NAME     a public name the guest must resolve and reach on port 80
                          (default example.com)
  --resolved-name NAME    a public name the guest resolves while the address of
                          --allowed-name is denied; none of its addresses may be that
                          address (default example.org)
  --marks-bits N          the node's range holds 2^N - 1 marks, N from 2 to 16 (default 4)
  --size SIZE             scratch filesystem size (default 16G)
  --port-base PORT        first of three loopback ports (default 2715 + 1000 x slot)
  --report-dir DIR        report directory (default /tmp/native-epoch-acceptance.XXXXXX)
  --no-build              use the release binaries as they are
EOF
  exit 2
}

image=""
mount_dir=""
firecracker="${AGENTRUN_FIRECRACKER:-}"
kernel="${AGENTRUN_KERNEL:-}"
tools="${AGENTRUN_TOOLS:-}"
rootfs="${AGENTRUN_ROOTFS:-}"
probe_v4="${AGENTRUN_PROBE_V4:-}"
probe_v6="${AGENTRUN_PROBE_V6:-}"
dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
allowed_name="example.com"
resolved_name="example.org"
marks_bits=4
size="16G"
port_base=""
report_dir=""
build=1

while (( $# > 0 )); do
  case "$1" in
    --image | --mount | --firecracker | --kernel | --tools | --rootfs | --probe-v4 | --probe-v6 \
      | --dns-resolver | --allowed-name | --resolved-name | --marks-bits | --size | --port-base \
      | --report-dir)
      (( $# >= 2 )) || usage
      case "$1" in
        --image) image="$2" ;;
        --mount) mount_dir="$2" ;;
        --firecracker) firecracker="$2" ;;
        --kernel) kernel="$2" ;;
        --tools) tools="$2" ;;
        --rootfs) rootfs="$2" ;;
        --probe-v4) probe_v4="$2" ;;
        --probe-v6) probe_v6="$2" ;;
        --dns-resolver) dns_resolver="$2" ;;
        --allowed-name) allowed_name="$2" ;;
        --resolved-name) resolved_name="$2" ;;
        --marks-bits) marks_bits="$2" ;;
        --size) size="$2" ;;
        --port-base) port_base="$2" ;;
        --report-dir) report_dir="$2" ;;
      esac
      shift 2
      ;;
    --no-build) build=0; shift ;;
    *) usage ;;
  esac
done
[[ "${marks_bits}" =~ ^[0-9]+$ ]] && (( 10#${marks_bits} >= 2 && 10#${marks_bits} <= 16 )) || usage
marks_bits=$(( 10#${marks_bits} ))

# The network process runs under the deployed unit file unless the caller says otherwise.
export ACC_NET_UNIT="${ACC_NET_UNIT:-1}"

acc_slot_claim 1
port_base="${port_base:-$(acc_slot_port 2715)}"

[[ -n "${image}" && -n "${mount_dir}" && -n "${firecracker}" && -n "${kernel}" && -n "${tools}" \
  && -n "${rootfs}" && -n "${probe_v4}" && -n "${probe_v6}" && -n "${dns_resolver}" \
  && -n "${allowed_name}" && -n "${resolved_name}" && -n "${size}" ]] || usage
[[ "${port_base}" =~ ^[0-9]+$ ]] && (( 10#${port_base} > 0 && 10#${port_base} + 2 < 65536 )) || usage
port_base=$(( 10#${port_base} ))
acc_args_checked

report_dir="${report_dir:-$(mktemp -d /tmp/native-epoch-acceptance.XXXXXX)}"
acc_report_init "${report_dir}"
acc_require_socket_fit "${mount_dir}"

node_port="${port_base}"
ingress_port=$(( port_base + 1 ))
spare_port=$(( port_base + 2 ))
endpoint="http://127.0.0.1:${node_port}"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"
tenant_name="accept01"
secrets="${mount_dir}/secrets"
config="${mount_dir}/config"
node_config="${config}/node.toml"
capacity=$(( (1 << marks_bits) - 1 ))
marks_mask=$(( (0xffffffff << marks_bits) & 0xffffffff ))
marks_mask_hex="$(printf '%08x' "${marks_mask}")"
marks_prefix=$(( 0x80000000 | (ACC_SLOT << 26) ))
hub=""
marks_table=""
holder=""

# --- requirements --------------------------------------------------------------------------------

acc_require_host curl openssl python3 fuser ss mount nft ip nsenter getent
acc_require_agentrun_runtime "${firecracker}" "${kernel}"
firecracker="${ACC_FIRECRACKER}"
kernel="${ACC_KERNEL}"
acc_require_file "--tools" "${tools}"
acc_require_file "--rootfs" "${rootfs}"

for port in "${node_port}" "${ingress_port}" "${spare_port}"; do
  acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
done
for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}" "${allowed_name}:80"; do
  acc_reachable "${target}" || acc_die "${target} is not reachable; creates would be refused"
done

# Where a guest is sent when its name cannot be resolved: a probe of a closed network must not
# wait on a resolver that is not there.
allowed_address="$(getent ahostsv4 "${allowed_name}" | awk 'NR == 1 { print $1 }')"
[[ -n "${allowed_address}" ]] || acc_die "${allowed_name} has no IPv4 address"
resolved_addresses="$(getent ahostsv4 "${resolved_name}" | awk '{ print $1 }' | sort -u)"
[[ -n "${resolved_addresses}" ]] || acc_die "${resolved_name} has no IPv4 address"
! grep -qxF "${allowed_address}" <<< "${resolved_addresses}" \
  || acc_die "${resolved_name} resolves to ${allowed_address}, the address step 5 denies"

acc_alone "at start"

if (( build )); then
  cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-cli \
    > "${report_dir}/build.log" 2>&1 \
    || acc_die "release build failed: $(tail -3 "${report_dir}/build.log" | tr '\n' ' ')"
fi

# --- teardown ------------------------------------------------------------------------------------

teardown() {
  acc_stop_checked node
  acc_kill_on_scratch "${firecracker}"
  acc_close_backings "${mount_dir}/run"
  acc_stop_checked node-remote
  acc_stop_checked node-net
  [[ -d "${mount_dir}/config" ]] && cp -r "${mount_dir}/config" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${firecracker}"
  acc_cgroup_tree_destroy "${report_dir}/node.log"
  acc_native_net_destroy "${report_dir}/node.log" "${node_config}"
  local unported
  unported="$(acc_unported_list)"
  [[ -n "${unported}" ]] && acc_note "not yet ported: ${unported}"
  if (( ${ACC_FAILURES:-0} > 0 )); then
    acc_note "RESULT ${ACC_FAILURES} step(s) failed; report in ${report_dir}"
    exit 1
  fi
  acc_note "RESULT native epoch acceptance passed; report in ${report_dir}"
  exit 0
}

acc_scratch_create "${image}" "${mount_dir}" "${size}" \
  || acc_die "the scratch filesystem ${image} could not be made at ${mount_dir}"
# The held socket's process is the drill's own child; a run that dies while it holds the
# socket must not leave it to fail a later run's retirement.
trap '[[ -n "${holder}" ]] && kill "${holder}" 2>/dev/null; teardown' EXIT
export ACC_RUN_DIR="${ACC_RUN_DIR:-${mount_dir}/run}"

mkdir -p "${mount_dir}/node" "${mount_dir}/artifacts" "${secrets}" "${config}"
chmod 0700 "${secrets}"

env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR="${mount_dir}/node" AGENTRUN_ARTIFACT_ROOT="${mount_dir}/artifacts" \
  scripts/doctor.sh > "${report_dir}/doctor.log" 2>&1 \
  || acc_die "scripts/doctor.sh failed: $(grep FAIL "${report_dir}/doctor.log" | tr '\n' ' ')"

cp --reflink=auto "${rootfs}" "${mount_dir}/rootfs.ext4" && chmod 0444 "${mount_dir}/rootfs.ext4" \
  || acc_die "the template image could not be copied onto the scratch filesystem"
acc_stage_tools "${tools}" "${mount_dir}" || acc_die "the tools drive ${tools} could not be staged"
tools="${ACC_TOOLS}"
for name in admin-token control-token tenant-token ingress-forwarding-key; do
  acc_secret "${secrets}/${name}" || acc_die "the secret ${secrets}/${name} could not be made"
done

# The deny file is the shipped example unchanged.
cp deploy/deny.always.example "${config}/deny.always"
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
acc_native_plane "${node_config}"
# The slot's node id, after checking the host holds no other node's tables of that name.
acc_slot_node "${node_config}" node1
# A unit-run network process runs under the plane's own account.
acc_net_unit_prepare "${node_config}"
# The node's whole range is narrowed to a few marks inside its slot's plane, so no other node's
# range holds them.
acc_toml_set "${node_config}" network.native marks \
  "\"$(printf '0x%08x-0x%08x' "${marks_prefix}" $(( marks_prefix | (~marks_mask & 0xffffffff) )))\""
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
# No audit file here: the shipped file names one outside this run's filesystem.
acc_toml_drop "${node_config}" network.audit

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
last_lines() { # <log> [count]
  tail -"${2:-3}" "$1" 2>/dev/null | tr '\n' ' '
}

# The network process is started by a function, because the drill starts it twice and the old
# process's socket file would satisfy the wait before the new process has bound its own.
start_net() {
  rm -f "${mount_dir}/run/net/net.sock"
  acc_start_net node "${report_dir}/net.log" "${bin}/agentrund" "${node_config}"
  acc_wait_net "${mount_dir}/run" node-net 60
}
start_node() {
  acc_start_node node "${report_dir}/node.log" env RUST_LOG="agentrun=info,warn" \
    "${bin}/agentrund" --config "${node_config}"
  acc_wait_port "${node_port}" node 240 || return 1
  acc_wait_ready "${node_port}" node 240 || return 1
}

# One attempt and no retry; the refusal goes to standard error, because the caller captures
# standard output as the id.
create_guest() {
  local answer id
  answer="$(tenant --attempts 1 sandbox create --template acceptance --vcpus 1 --mem-mib 512 2>&1)"
  printf '%s\n' "${answer}" >> "${report_dir}/cli.log"
  id="$(sandbox_id <<< "${answer}")"
  if [[ -z "${id}" ]]; then
    acc_note "the create was refused: ${answer}" >&2
    return 1
  fi
  printf '%s\n' "${id}"
}

# The generations in the hub's guest gate.
open_generations() {
  ip netns exec "${hub}" nft list set inet ar_hub guest_open 2>/dev/null \
    | sed -n '/elements/,$p' | grep -o '0x[0-9a-f]\{8\}'
}
open_jail_gates() {
  open_generations | wc -l
}
# The TAP of each open generation, from the steer map.
jails_with_open_gate() {
  local steer generation
  steer="$(ip netns exec "${hub}" nft list map netdev ar_steer steer 2>/dev/null)"
  for generation in $(open_generations); do
    grep -o "${generation} : \"[^\"]*\"" <<< "${steer}" | sed 's/.*"\([^"]*\)"/\1/'
  done
}
# Every TAP of the hub.
jails() {
  ip -n "${hub}" -br link show type tun 2>/dev/null | awk '{ print $1 }'
}
metrics() {
  curl -sS -H "Authorization: Bearer $(cat "${secrets}/control-token")" "${endpoint}/metrics" 2>/dev/null
}
marks_remaining() {
  metrics | awk '$1 == "agentrun_native_marks_remaining" { print $2 }'
}
# Marks the host's output gate lets through.
open_marks() {
  nft list set inet "${marks_table}" open 2>/dev/null | grep -o '0x[0-9a-f]\{8\}' | wc -l
}
expect_open_marks() { # <description> <count>
  local actual="" attempt
  for attempt in $(seq 20); do
    actual="$(open_marks)"
    [[ "${actual}" == "$2" ]] && break
    sleep 0.25
  done
  acc_expect "$1" "$2" "${actual}"
}
# Sockets that carry a mark of the node's range and have a holder: not what a closed connection
# leaves with no process (TIME-WAIT, or a close the peer has not acknowledged), which the gate
# keeps from sending, the kernel ends by itself and retiring an epoch destroys.
marked_sockets() {
  ss -H -tuan fwmark = "0x$(printf '%08x' "${marks_prefix}")/0x${marks_mask_hex}" 2> /dev/null \
    | awk '$2 ~ /^(ESTAB|SYN-SENT|SYN-RECV|UNCONN|LISTEN|CLOSE-WAIT)$/' | wc -l
}
# The raw log: the patterns hold no field, so colour sequences cannot split them.
log_count() { # <pattern>
  local count
  count="$(grep -c "$1" "${report_dir}/node.log" 2>/dev/null)"
  echo "${count:-0}"
}

IFS= read -r -d '' retiring_program <<'PY' || true
import json
import sys

try:
    document = json.loads(sys.stdin.read())
except ValueError:
    document = {}
print(1 if isinstance(document, dict) and document.get("traffic_degraded") is True else 0)
PY

epoch_retiring() {
  curl -s --max-time 10 "${endpoint}/readyz" 2>/dev/null | python3 -c "${retiring_program}"
}
await_retired() { # <count> <seconds>
  local count="$1" seconds="$2" attempt
  for attempt in $(seq $(( seconds * 2 ))); do
    (( $(log_count "mark epoch was retired") >= count )) && break
    sleep 0.5
  done
  acc_expect "the node has retired ${count} epochs" "${count}" "$(log_count "mark epoch was retired")"
}

# The guest probe: `<tries> <name to resolve> <address to reach> [name the request carries]`. The
# host's own way out may lose packets: a connection that times out is tried again up to <tries>
# times, and any other end is the answer. The lookup runs on a daemon thread that is joined for 6 s and then left behind, because the resolver gives
# an unanswered lookup many seconds of retries; os._exit keeps it from holding the process.
IFS= read -r -d '' guest_probe <<'PY' || true
import os
import socket
import sys
import threading

tries, name, address = int(sys.argv[1]), sys.argv[2], sys.argv[3]
host = sys.argv[4] if len(sys.argv) > 4 else name
result = {}


def lookup():
    try:
        infos = socket.getaddrinfo(name, 80, socket.AF_INET, socket.SOCK_STREAM)
        result["address"] = infos[0][4][0] if infos else None
    except OSError as error:
        result["error"] = str(error) or repr(error)


thread = threading.Thread(target=lookup, daemon=True)
thread.start()
thread.join(6)
if result.get("address"):
    print(f"PASS resolves {name}", flush=True)
else:
    print(f"FAIL resolves {name}: {result.get('error') or 'no answer'}", flush=True)
for left in range(tries - 1, -1, -1):
    try:
        with socket.create_connection((address, 80), timeout=4) as stream:
            stream.settimeout(4)
            stream.sendall(f"HEAD / HTTP/1.0\r\nHost: {host}\r\n\r\n".encode())
            answer = stream.recv(64)
        if answer.startswith(b"HTTP/"):
            print(f"PASS reaches {address}", flush=True)
        else:
            print(f"FAIL reaches {address}: answered {answer!r}", flush=True)
    except OSError as error:
        if left and isinstance(error, socket.timeout):
            continue
        print(f"FAIL reaches {address}: {str(error) or repr(error)}", flush=True)
    break
sys.stdout.flush()
os._exit(0)
PY

probe() { # <label> <sandbox> <probe arguments...>: the probe's answer, logged under the label
  local label="$1" id="$2" answer
  shift 2
  answer="$(tenant sandbox exec "${id}" -- python3 -c "${guest_probe}" "$@" 2>&1)"
  printf '== %s %s\n%s\n' "${label}" "${id}" "${answer}" >> "${report_dir}/probe.log"
  printf '%s\n' "${answer}"
}
guest_network() { # <label> <sandbox> <pass|fail>
  local label="$1" id="$2" want="$3" answer tries=8
  # A guest with no network times out by right.
  [[ "${want}" == pass ]] || tries=1
  answer="$(probe "${label}" "${id}" "${tries}" "${allowed_name}" "${allowed_address}")"
  if [[ "${want}" == pass ]]; then
    if (( $(grep -c '^PASS' <<< "${answer}") == 2 )); then
      acc_pass "${label}: the guest has its network"
    else
      acc_fail "${label}: the guest lacks its network: $(tr '\n' ' ' <<< "${answer}")"
    fi
  else
    if (( $(grep -c '^FAIL' <<< "${answer}") == 2 )); then
      acc_pass "${label}: the guest has no network"
    else
      acc_fail "${label}: the guest still reaches the network: $(tr '\n' ' ' <<< "${answer}")"
    fi
  fi
}
# A guest that is cut off resolves nothing, and one under the old file reaches the address. The
# name resolved is not the denied address's, because a DNS answer that holds a denied address is
# refused whole; and the network process refuses a denied flow at once, so a time-out says
# nothing of the deny file.
guest_denied() { # <label> <sandbox>
  local label="$1" id="$2" answer
  answer="$(probe "${label}" "${id}" 8 "${resolved_name}" "${allowed_address}" "${allowed_name}")"
  if grep -q '^PASS resolves' <<< "${answer}" \
    && grep -qF "FAIL reaches ${allowed_address}" <<< "${answer}" \
    && ! grep -qF "FAIL reaches ${allowed_address}: timed out" <<< "${answer}"; then
    acc_pass "${label}: the guest resolves ${resolved_name} and is denied ${allowed_address}"
  else
    acc_fail "${label}: the guest is not under the new deny file: $(tr '\n' ' ' <<< "${answer:-no answer}")"
  fi
}

# A guest that is served resolves a name whatever deny file judges it: the name's addresses
# are in neither file.
guest_resolves() { # <label> <sandbox>
  local label="$1" id="$2" answer
  answer="$(probe "${label}" "${id}" 1 "${resolved_name}" "${allowed_address}" "${allowed_name}")"
  if grep -q '^PASS resolves' <<< "${answer}"; then
    acc_pass "${label}: the guest resolves ${resolved_name}"
  else
    acc_fail "${label}: the guest is not served: $(tr '\n' ' ' <<< "${answer:-no answer}")"
  fi
}
# The worker versions the node has made active: each is the line it logs when a group of a
# changed executable, settings or deny file is prepared, from which that version takes the
# executions placed.
worker_versions() {
  log_count "an egress worker version takes the executions placed from now on"
}
await_worker_version() { # <count> <what changed>
  local count="$1" attempt
  for attempt in $(seq 120); do
    (( $(worker_versions) >= count )) && break
    sleep 0.25
  done
  acc_expect "a worker version of $2 takes the executions placed from now on" "${count}" "$(worker_versions)"
}

# Spends every mark the epoch has left. Each is a cold create: this node holds no warm stock.
spend_marks() {
  local spent=0 create_ns=0 first_ns=0 kill_ns=0 remaining t0 t1 t2 t3 id
  while remaining="$(marks_remaining)" && [[ "${remaining}" =~ ^[0-9]+$ ]] && (( remaining > 0 )); do
    t0="$(date +%s%N)"
    if ! id="$(create_guest)"; then
      acc_fail "a create was refused while ${spent} marks had been spent here"
      return 1
    fi
    t1="$(date +%s%N)"
    tenant sandbox exec "${id}" -- true >> "${report_dir}/cli.log" 2>&1 || acc_fail "the first command in ${id} failed"
    t2="$(date +%s%N)"
    succeeds "kill ${id}" tenant sandbox delete "${id}"
    t3="$(date +%s%N)"
    create_ns=$(( create_ns + t1 - t0 ))
    first_ns=$(( first_ns + t2 - t0 ))
    kill_ns=$(( kill_ns + t3 - t2 ))
    spent=$(( spent + 1 ))
  done
  acc_note "spent ${spent} marks; the epoch has $(marks_remaining) left"
  if (( spent > 0 )); then
    acc_note "cold creates, as the command line saw them, mean over ${spent}: create $(( create_ns / spent / 1000000 )) ms, create and first command $(( first_ns / spent / 1000000 )) ms, kill $(( kill_ns / spent / 1000000 )) ms"
  fi
}
# A create of a node whose marks are spent is a retryable refusal.
expect_refused() { # <label>
  local label="$1" answer id
  answer="$(tenant --attempts 1 sandbox create --template acceptance --vcpus 1 --mem-mib 512 2>&1)"
  printf '== %s\n%s\n' "${label}" "${answer}" >> "${report_dir}/cli.log"
  id="$(sandbox_id <<< "${answer}")"
  if [[ -n "${id}" ]]; then
    acc_fail "${label}: a create was served"
    tenant sandbox delete "${id}" >> "${report_dir}/cli.log" 2>&1
    return 0
  fi
  if grep -qi 'cannot take this request now\|unavailable\|503' <<< "${answer}"; then
    acc_pass "${label}: a create is refused as unavailable"
  else
    acc_fail "${label}: a create was refused for another reason: $(tr '\n' ' ' <<< "${answer}")"
  fi
}

# --- the node's processes ------------------------------------------------------------------------

acc_start_remote node "${report_dir}/remote.log" "${bin}/agentrund" "${node_config}"
acc_wait_remote "${mount_dir}/run" node-remote 120 \
  || acc_die "the remote process did not serve: $(last_lines "${report_dir}/remote.log")"
start_net || acc_die "the network process did not serve: $(last_lines "${report_dir}/net.log")"
start_node || acc_die "the node did not serve: $(last_lines "${report_dir}/node.log")"

names_node="$(acc_toml_get "${node_config}" node node_id "")"
[[ -n "${names_node}" ]] \
  || acc_die "the node's configuration names no node id for its marks table: ${node_config}"
marks_table="ar_marks_${names_node}"
names_line="$(acc_log_plain "${report_dir}/node.log" | grep -h "the node's marks are claimed and its hub is ensured" | tail -1)"
hub="$(sed -n 's/.* hub=\([^ ]*\).*/\1/p' <<< "${names_line}")"
[[ -n "${hub}" ]] || acc_die "the node did not log the name of its hub: $(last_lines "${report_dir}/node.log")"
acc_note "native network: hub ${hub}, claim table ${marks_table}, marks $(printf '0x%08x/0x%s' "${marks_prefix}" "${marks_mask_hex}")"

# --- the steps -----------------------------------------------------------------------------------

acc_expect "the node's range holds ${capacity} marks" "${capacity}" "$(marks_remaining)"

# 1. Spent marks refuse a create and cut nothing.
first="$(create_guest)" || acc_die "a sandbox did not boot"
second="$(create_guest)" || acc_die "a second sandbox did not boot"
acc_pass "${first} and ${second} booted"
guest_network "the first guest at boot" "${first}" pass
guest_network "the second guest at boot" "${second}" pass
spend_marks
acc_expect "the epoch has no mark left" 0 "$(marks_remaining)"
expect_refused "with every mark spent"
guest_network "the first guest with the marks spent" "${first}" pass
expect_open_marks "the host's gate holds the two live guests' marks" 2

# 2. The next start retires the epoch.
acc_stop_checked node
start_node || acc_die "the node did not serve after its restart: $(last_lines "${report_dir}/node.log")"
acc_expect "the start retired the epoch" 1 "$(log_count "mark epoch was retired")"
acc_expect "the new epoch has every mark but the live guests'" "$(( capacity - 2 ))" "$(marks_remaining)"
guest_network "the first guest after the epoch was retired" "${first}" pass
guest_network "the second guest after the epoch was retired" "${second}" pass
third="$(create_guest)" || acc_die "a create after the epoch was retired was refused"
acc_pass "${third} booted in the new epoch"
guest_network "a guest created in the new epoch" "${third}" pass
expect_open_marks "the host's gate holds the three live guests' marks and no other" 3
succeeds "kill ${third}" tenant sandbox delete "${third}"
expect_open_marks "the killed guest's mark left the host's gate" 2

# 3. A start with the network process down. An exec to a guest goes through the network
# process, so it cannot be the judge here: the slot checks read the kernel.
spend_marks
live_jails="$(jails_with_open_gate | tr '\n' ' ')"
acc_expect "two slots let a guest through" 2 "$(wc -w <<< "${live_jails}")"
acc_stop_checked node
acc_stop_checked node-net
acc_note "starting the node with no network process; its egress workers answer the retirement"
start_node || acc_die "the node did not serve with no network process: $(last_lines "${report_dir}/node.log")"
await_retired 2 30
acc_expect "the start finished the retirement" 0 "$(log_count "mark epoch could not be retired")"
acc_expect "the node's epoch is not retiring" 0 "$(epoch_retiring)"
# Read whole first: grep -q leaves at its first match, and under pipefail a listing still being
# written would fail the pipe.
present_jails="$(jails)"
for tap in ${live_jails}; do
  if grep -qxF "${tap}" <<< "${present_jails}"; then
    acc_pass "${tap} still exists: the guest keeps the slot it lives on"
  else
    acc_fail "${tap} was destroyed under a running guest"
  fi
done
start_net || acc_die "the network process did not serve again: $(last_lines "${report_dir}/net.log")"
guest_network "the first guest once the network process is back" "${first}" pass
guest_network "the second guest once the network process is back" "${second}" pass
fourth="$(create_guest)" || acc_die "a create once the network process is back was refused"
acc_pass "${fourth} booted"
guest_network "a guest created once the network process is back" "${fourth}" pass

# 4. A socket of the epoch held open. The mark is unsigned and may not fit a C int, so it is
# passed as its bytes.
spend_marks
IFS= read -r -d '' held_program <<'PY' || true
import socket
import struct
import sys
import time

held = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
held.setsockopt(socket.SOL_SOCKET, 36, struct.pack("=I", int(sys.argv[1])))  # SO_MARK
held.bind(("127.0.0.1", 0))
print("held", flush=True)
time.sleep(600)
PY
python3 -c "${held_program}" "$(( marks_prefix | 1 ))" > "${report_dir}/held-socket.log" 2>&1 &
holder=$!
for _ in $(seq 50); do
  grep -q held "${report_dir}/held-socket.log" 2>/dev/null && break
  sleep 0.1
done
acc_expect "a process holds a socket of the epoch" 1 "$(grep -c held "${report_dir}/held-socket.log")"
acc_stop_checked node
start_node || acc_die "the node did not serve with a socket of its epoch held: $(last_lines "${report_dir}/node.log")"
acc_expect "the start could not finish the retirement" 1 "$(log_count "mark epoch could not be retired at start")"
retried=0
for _ in $(seq 60); do
  if (( $(log_count "mark epoch could not be retired yet") >= 2 )); then
    retried=1
    break
  fi
  sleep 0.5
done
acc_expect "the node tried again after its backoff, and failed while the socket is held" 1 "${retried}"
acc_expect "the node's epoch is retiring while the socket is held" 1 "$(epoch_retiring)"
expect_refused "while a socket of the epoch is held"
kill "${holder}" 2>/dev/null
wait "${holder}" 2>/dev/null
holder=""
await_retired 3 180
acc_expect "the node finished the retirement once the socket was closed" 1 \
  "$(log_count "mark epoch was retired while it served")"
acc_expect "the node's epoch is no longer retiring" 0 "$(epoch_retiring)"
guest_network "the first guest after the held socket was closed" "${first}" pass
guest_network "the second guest after the held socket was closed" "${second}" pass

# 5. A start under a changed deny file. A process reads the file once, at its start, and an
# egress worker is a process of a version that names the file's contents: a guest created once
# a group of the new contents takes executions is refused the address the file names. A start
# burns the rest of a block of marks larger than this node's whole range, so each start here
# retires the epoch too and admits the running guests again in its first moments, in a group
# of whichever version takes executions then: they must be served, and which file judges what
# they reach is not judged here (the drill of a guest's reach holds a running guest's side of a
# changed file, on a node whose start retires no epoch).
versions_before="$(worker_versions)"
cp "${config}/deny.always" "${config}/deny.always.before"
echo "${allowed_address}/32" >> "${config}/deny.always"
acc_stop_checked node
start_node || acc_die "the node did not serve under a changed deny file: $(last_lines "${report_dir}/node.log")"
await_worker_version "$(( versions_before + 1 ))" "the tightened deny file"
fifth="$(create_guest)" || acc_die "a create under the tightened deny file was refused"
guest_denied "a guest created under the tightened deny file" "${fifth}"
guest_resolves "the first guest after the start under the tightened deny file" "${first}"
guest_resolves "the second guest after the start under the tightened deny file" "${second}"
guest_resolves "the fourth guest after the start under the tightened deny file" "${fourth}"
succeeds "kill ${fifth}" tenant sandbox delete "${fifth}"
cp "${config}/deny.always.before" "${config}/deny.always"
acc_stop_checked node
start_node || acc_die "the node did not serve once the deny file was restored: $(last_lines "${report_dir}/node.log")"
await_worker_version "$(( versions_before + 2 ))" "the restored deny file"
sixth="$(create_guest)" || acc_die "a create once the deny file was restored was refused"
guest_network "a guest created once the deny file was restored" "${sixth}" pass
guest_resolves "the first guest once the deny file was restored" "${first}"
guest_resolves "the second guest once the deny file was restored" "${second}"
guest_resolves "the fourth guest once the deny file was restored" "${fourth}"
succeeds "kill ${sixth}" tenant sandbox delete "${sixth}"

# Nothing is left.
for id in "${first}" "${second}" "${fourth}"; do
  succeeds "kill ${id}" tenant sandbox delete "${id}"
done
expect_open_marks "the host's gate holds no mark once every guest is gone" 0
for _ in $(seq 20); do
  [[ "$(marked_sockets)" == 0 ]] && break
  sleep 0.5
done
left="$(marked_sockets)"
acc_expect "no socket on the host carries a mark of the node's range" 0 "${left}"
if [[ "${left}" != 0 ]]; then
  acc_note "sockets left: $(ss -H -tuanp fwmark = "0x$(printf '%08x' "${marks_prefix}")/0x${marks_mask_hex}" 2>/dev/null | tr '\n' ';')"
fi

acc_alone "at end"
