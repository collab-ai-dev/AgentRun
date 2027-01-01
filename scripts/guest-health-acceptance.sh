#!/usr/bin/env bash
# A booted Firecracker guest's health: where the agent runs and what it is held to, what happens
# when a command passes that limit, supervision, the node's check of an unresponsive agent, the
# memory guard, and the diagnostics store.
#
# Usage and diagnostics are read over the control credential at the node's internal routes, every
# field pulled by a Python expression that prints `absent` for a missing one, so a missing field
# is a readable failure rather than a traceback.
#
# Every step is a PASS or FAIL line of <report>/summary.txt and the last line is its RESULT. A
# failed step never stops the run; only a missing precondition does.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 1
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh
# shellcheck source=scripts/acceptance-env.sh
source scripts/acceptance-env.sh

usage() {
  cat >&2 <<'EOF'
usage: scripts/guest-health-acceptance.sh --image FILE --mount DIR [options]

  --image FILE              scratch filesystem image to create; must not exist
  --mount DIR               where it is mounted; absent or empty, at most 46 bytes
  --firecracker BINARY      the prepared current-source Firecracker ($AGENTRUN_FIRECRACKER)
  --kernel VMLINUX          the prepared guest kernel ($AGENTRUN_KERNEL)
  --tools IMAGE             tools drive, with IMAGE.manifest beside it ($AGENTRUN_TOOLS)
  --rootfs IMAGE            template image: a plain ext4 image that carries no agent ($AGENTRUN_ROOTFS)
  --probe-v4 HOST:PORT      a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V4)
  --probe-v6 [ADDR]:PORT    a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V6)
  --dns-resolver ADDR:PORT  a resolver reachable over UDP and TCP ($AGENTRUN_DNS_RESOLVER)
  --size SIZE               scratch filesystem size (8G)
  --port-base PORT          first of three loopback ports (2690 + 1000 x the slot)
  --report-dir DIR          summary, logs and configuration (mktemp -d /tmp/guest-health-acceptance.XXXXXX)
  --no-build                use the release binaries as they are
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
size="8G"
port_base=""
report_dir=""
build=1

while (( $# > 0 )); do
  case "$1" in
    --image) (( $# >= 2 )) || usage; image="$2"; shift 2 ;;
    --mount) (( $# >= 2 )) || usage; mount_dir="$2"; shift 2 ;;
    --firecracker) (( $# >= 2 )) || usage; firecracker="$2"; shift 2 ;;
    --kernel) (( $# >= 2 )) || usage; kernel="$2"; shift 2 ;;
    --tools) (( $# >= 2 )) || usage; tools="$2"; shift 2 ;;
    --rootfs) (( $# >= 2 )) || usage; rootfs="$2"; shift 2 ;;
    --probe-v4) (( $# >= 2 )) || usage; probe_v4="$2"; shift 2 ;;
    --probe-v6) (( $# >= 2 )) || usage; probe_v6="$2"; shift 2 ;;
    --dns-resolver) (( $# >= 2 )) || usage; dns_resolver="$2"; shift 2 ;;
    --size) (( $# >= 2 )) || usage; size="$2"; shift 2 ;;
    --port-base) (( $# >= 2 )) || usage; port_base="$2"; shift 2 ;;
    --report-dir) (( $# >= 2 )) || usage; report_dir="$2"; shift 2 ;;
    --no-build) build=0; shift ;;
    *) usage ;;
  esac
done

# One plane of the host, before anything else touches it; the ports move with the slot.
acc_slot_claim 1 || acc_die "no plane of this host could be claimed"
[[ -n "${port_base}" ]] || port_base="$(acc_slot_port 2690)"

for value in "${image}" "${mount_dir}" "${firecracker}" "${kernel}" "${tools}" "${rootfs}" \
  "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  [[ -n "${value}" ]] || usage
done
[[ "${port_base}" =~ ^[0-9]+$ ]] && (( 10#${port_base} > 0 && 10#${port_base} + 2 < 65536 )) || usage
port_base=$(( 10#${port_base} ))
acc_args_checked

[[ -n "${report_dir}" ]] || report_dir="$(mktemp -d /tmp/guest-health-acceptance.XXXXXX)"
acc_report_init "${report_dir}"
report_dir="${ACC_REPORT_DIR}"

node_port="${port_base}"
ingress_port=$(( port_base + 1 ))
transport_port=$(( port_base + 2 ))
endpoint="http://127.0.0.1:${node_port}"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"

acc_require_host curl openssl python3 fuser ss mount df
acc_require_agentrun_runtime "${firecracker}" "${kernel}" || acc_die "the Firecracker and kernel pair is not this tree's"
firecracker="${ACC_FIRECRACKER:-${firecracker}}"
kernel="${ACC_KERNEL:-${kernel}}"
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

# The host processes a step left running in the background: the execs of a load.
nf_background=()
nf_reap() {
  local pid
  for pid in "${nf_background[@]}"; do
    kill "${pid}" 2>/dev/null
    wait "${pid}" 2>/dev/null
  done
  nf_background=()
}

teardown() {
  nf_reap
  acc_stop_checked node
  acc_kill_on_scratch "${firecracker}"
  acc_close_backings "${mount_dir}/run"
  acc_stop_checked node-remote
  acc_stop_checked node-net
  [[ -d "${mount_dir}/config" ]] && cp -r "${mount_dir}/config" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${firecracker}"
  acc_cgroup_tree_destroy "${report_dir}/node.log"
  acc_native_net_destroy "${report_dir}/node.log"
  acc_result "guest health acceptance" "${report_dir}"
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

cp deploy/agentrund.example.toml "${node_toml}"
nf_fit_node_file "${node_toml}"
acc_node_dirs "${node_toml}" "${data_dir}"
acc_toml_set "${node_toml}" node run_dir "\"${mount_dir}/run\""
acc_toml_set "${node_toml}" api listen "\"127.0.0.1:${node_port}\""
acc_toml_set "${node_toml}" vmm.firecracker binary "\"$(readlink -f "${firecracker}")\""
acc_toml_set "${node_toml}" vmm.firecracker kernel "\"$(readlink -f "${kernel}")\""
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
# A stopped guest is reported within three probe periods and their checks' bound; several
# samples land inside one step; the ring reaches the node's file while the step still runs. The
# watermark stays at its default, 75.
acc_toml_set "${node_toml}" lifecycle agent_probe_period_secs 2
acc_toml_set "${node_toml}" diagnostics period_secs 1
acc_toml_set "${node_toml}" diagnostics drain_period_secs 2
printf '\n[[auth.tenants]]\nname = "accept01"\ntoken_file = "%s"\n' "${secrets}/tenant-token" >> "${node_toml}"
acc_overlay_template "${node_toml}" acceptance "${mount_dir}/rootfs.ext4" "${mount_dir}" "${bin}" \
  || acc_die "cannot make the acceptance overlay template"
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
sandbox_id() { grep -oE "ar1-[0-9a-z]{8}-[0-9a-z]{25}-[0-9a-z]{8}" | head -1; }
succeeds() { # <description> <command...>
  local description="$1"; shift
  if "$@" >> "${report_dir}/cli.log" 2>&1; then acc_pass "${description}"; else acc_fail "${description}"; fi
}

# A create; the new sandbox's ID in ${created}, empty when it was refused.
created=""
create() { # <what> <create arguments...>
  local what="$1" out; shift
  out="$(tenant create "$@" 2>&1)"
  printf '%s\n' "${out}" >> "${report_dir}/cli.log"
  created="$(sandbox_id <<< "${out}")"
  if [[ -n "${created}" ]]; then
    acc_pass "${what}: ${created}"
  else
    acc_fail "${what}: $(tail -n 1 <<< "${out}")"
  fi
}

# A create from a whole request written to a file: the CLI has no flag for diagnostics or the
# memory guard.
requests=0
create_request() { # <what> <JSON request>
  local file
  requests=$(( requests + 1 ))
  file="${report_dir}/create-request-${requests}.json"
  printf '%s\n' "$2" > "${file}"
  create "$1" --request "${file}"
}

# A guest's VMM from the owner manifest its driver published: its pid and its vCPUs.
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
    if (owner.get("owner_lease") or {}).get("sandbox_id") != wanted:
        continue
    vcpus = ((owner.get("spec") or {}).get("size") or {}).get("vcpus")
    print(owner.get("pid"), vcpus)
    break
PY
}

# A script's standard output in the guest; its standard error goes to cli.log.
in_guest() { # <sandbox-id> <shell script>
  tenant exec "$1" -- sh -c "$2" 2>> "${report_dir}/cli.log"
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

# Polls a reading until an expression over it is True.
await_json() { # <reader> <sandbox-id> <expression> <seconds>
  local deadline
  deadline=$(( $(acc_now_ms) + $4 * 1000 ))
  while :; do
    [[ "$("$1" "$2" | pick "$3")" == True ]] && return 0
    (( $(acc_now_ms) >= deadline )) && return 1
    sleep 0.5
  done
}
await_usage() { await_json sandbox_usage "$@"; }
await_samples() { await_json sandbox_diagnostics "$@"; }

# Polls the agent until an exec answers.
await_guest() { # <sandbox-id> <seconds>
  local deadline
  deadline=$(( $(acc_now_ms) + $2 * 1000 ))
  until tenant exec "$1" -- true >> "${report_dir}/cli.log" 2>&1; do
    (( $(acc_now_ms) >= deadline )) && return 1
    sleep 1
  done
}

# The workload's limit, in bytes.
memory_max() { # <sandbox-id>
  in_guest "$1" 'cat /sys/fs/cgroup/user/memory.max'
}

# Polls the workload's limit until a comparison with <bytes> holds; prints the last reading.
await_limit() { # <sandbox-id> <-gt|-eq> <bytes> <seconds>
  local limit="" deadline
  deadline=$(( $(acc_now_ms) + $4 * 1000 ))
  while :; do
    limit="$(memory_max "$1")"
    [[ "${limit}" =~ ^[0-9]+$ ]] && [ "${limit}" "$2" "$3" ] && break
    (( $(acc_now_ms) >= deadline )) && break
    sleep 0.5
  done
  printf '%s\n' "${limit:-absent}"
}

# An exec the guest's OOM killer ends: with -o json, which alone carries oom_killed.
oom_exec() { # <sandbox-id> <shell script>
  tenant exec -o json "$1" -- sh -c "$2" 2>> "${report_dir}/cli.log"
}

# The load the guard is asked to end: a file of the root disk to churn (a tmpfs never refaults,
# so dd would meet the cgroup's OOM killer first and the guard would never act), a hog that holds
# 395 MiB, and a reader that churns the file's pages at the limit.
start_churn() { # <sandbox-id>
  in_guest "$1" 'dd if=/dev/urandom of=/var/tmp/big bs=1M count=120 2>/dev/null && sync' \
    >> "${report_dir}/cli.log"
  tenant exec "$1" -- sh -c 'dd if=/dev/zero bs=395M count=1 | sleep 170' >> "${report_dir}/cli.log" 2>&1 &
  nf_background+=("$!")
  tenant exec "$1" -- sh -c 'while :; do cat /var/tmp/big > /dev/null; done' >> "${report_dir}/cli.log" 2>&1 &
  nf_background+=("$!")
}

boot_request='{"source": {"kind": "boot", "template": "acceptance", "vcpus": 1, "mem_mib": 512}, "diagnostics": {"enabled": true}}'

# ---------------------------------------------------------------------------------------------
acc_note "1. the workload's cgroup"
create "a 512 MiB boot" --template acceptance --vcpus 1 --mem-mib 512
id="${created}"
acc_expect "the agent is PID 1" agentrun-agent "$(in_guest "${id}" 'cat /proc/1/comm')"
acc_expect "the agent's cgroup" "0::/user" "$(in_guest "${id}" 'cat /proc/1/cgroup')"
read -r mem_kib page_bytes user_max <<< "$(in_guest "${id}" \
  'echo "$(sed -n "s/^MemTotal: *\([0-9]*\) kB$/\1/p" /proc/meminfo) $(getconf PAGESIZE) $(cat /sys/fs/cgroup/user/memory.max)"')"
if [[ "${mem_kib}" =~ ^[0-9]+$ && "${page_bytes}" =~ ^[0-9]+$ ]] && (( page_bytes > 0 )); then
  mem_total=$(( mem_kib * 1024 ))
  reserve=$(( mem_total / 8 < 134217728 ? mem_total / 8 : 134217728 ))
  # The kernel keeps a cgroup's limit in whole pages, so the agent's value reads back rounded.
  acc_expect "user/memory.max is MemTotal less min(MemTotal / 8, 128 MiB), in whole pages" \
    "$(( (mem_total - reserve) / page_bytes * page_bytes ))" "${user_max:-absent}"
else
  acc_fail "the guest's MemTotal and page size read '${mem_kib:-} ${page_bytes:-}'"
fi

acc_note "2. the guest's tmpfs mounts"
# /tmp is a directory of the root, on the writable disk.
acc_expect "/tmp has no mount of its own" none \
  "$(in_guest "${id}" 'awk '\''$2 == "/tmp" {print $3; n++} END {if (!n) print "none"}'\'' /proc/mounts')"
acc_expect "/tmp's mode" 1777 "$(in_guest "${id}" 'stat -c %a /tmp')"
# Bounded: no process's end gives a tmpfs's memory back.
acc_expect "/run is a tmpfs of 65536 KiB" "tmpfs 65536" \
  "$(in_guest "${id}" 'set -- $(stat -f -c "%b %S" /run); echo "$(awk '\''$2 == "/run" {t = $3} END {print t}'\'' /proc/mounts) $(( $1 * $2 / 1024 ))"')"
read -r shm_kib mem_kib <<< "$(in_guest "${id}" \
  'set -- $(stat -f -c "%b %S" /dev/shm); echo "$(( $1 * $2 / 1024 )) $(sed -n "s/^MemTotal: *\([0-9]*\) kB$/\1/p" /proc/meminfo)"')"
# The kernel rounds a share of the memory to whole pages.
if [[ "${shm_kib}" =~ ^[0-9]+$ && "${mem_kib}" =~ ^[0-9]+$ ]] \
  && (( shm_kib - mem_kib / 4 <= 4 && mem_kib / 4 - shm_kib <= 4 )); then
  acc_pass "/dev/shm is a quarter of MemTotal (${shm_kib} KiB of ${mem_kib} KiB)"
else
  acc_fail "/dev/shm is '${shm_kib:-}' KiB, not a quarter of MemTotal '${mem_kib:-}' KiB within 4 KiB"
fi

acc_note "3. an OOM kill, and a descendant's"
# tail keeps a line that never ends (/dev/zero has no newline), so it grows until the cgroup's
# limit ends it. The CLI reports an OOM kill in its JSON answer alone.
answer="$(oom_exec "${id}" 'exec tail /dev/zero')"
status=$?
printf '%s\n' "${answer}" >> "${report_dir}/cli.log"
if (( status != 0 )); then
  acc_pass "tail /dev/zero fails (exit ${status})"
else
  acc_fail "tail /dev/zero exited 0"
fi
acc_expect "the exec reports oom_killed" True "$(pick 'j["oom_killed"]' <<< "${answer}")"
succeeds "the next exec answers" tenant exec "${id}" -- true
await_usage "${id}" 'j["guest"]["oom_kills"] >= 1' 10
usage_now="$(sandbox_usage "${id}")"
acc_expect "usage.guest.oom_kills after one kill" 1 "$(pick 'j["guest"]["oom_kills"]' <<< "${usage_now}")"
acc_expect "the last kill's process" tail "$(pick 'j["guest"]["recent_oom_kills"][-1]["process"]' <<< "${usage_now}")"
# Which of the kernel and the guard reaches it first is a race; each counts once.
scope="$(pick 'j["guest"]["recent_oom_kills"][-1]["scope"]' <<< "${usage_now}")"
if [[ "${scope}" == cgroup || "${scope}" == early ]]; then
  acc_pass "the last kill's scope is cgroup or early (${scope})"
else
  acc_fail "the last kill's scope is '${scope}', not cgroup or early"
fi
# A kill the exec did not suffer itself is counted but not reported to it.
answer="$(oom_exec "${id}" 'tail /dev/zero; exit 0')"
status=$?
printf '%s\n' "${answer}" >> "${report_dir}/cli.log"
acc_expect "a shell whose child was OOM-killed exits" 0 "${status}"
acc_expect "the shell's exec reports oom_killed" False "$(pick 'j["oom_killed"]' <<< "${answer}")"
await_usage "${id}" 'j["guest"]["oom_kills"] >= 2' 10
acc_expect "usage.guest.oom_kills after the descendant's kill" 2 \
  "$(sandbox_usage "${id}" | pick 'j["guest"]["oom_kills"]')"

acc_note "4. supervision"
# One value of a supervised name's entry in the usage, by a Python expression over it (`e`).
supervised() { # <sandbox-id> <name> <expression>
  sandbox_usage "$1" \
    | pick "[$3 for e in j[\"guest\"][\"supervised\"] if e[\"name\"] == \"$2\"][0]"
}
await_supervised() { # <sandbox-id> <name> <expression> <seconds>
  await_usage "$1" "[$3 for e in j[\"guest\"][\"supervised\"] if e[\"name\"] == \"$2\"][0]" "$4"
}
# Each exec answers its command's first end, so both run beside the script.
start_supervised() { # <sandbox-id> <name> <exec options and command...>
  local sandbox="$1" name="$2"; shift 2
  tenant exec "${sandbox}" --name "${name}" "$@" >> "${report_dir}/cli.log" 2>&1 &
  nf_background+=("$!")
  if await_supervised "${sandbox}" "${name}" 'True' 15; then
    acc_pass "start ${name}, supervised"
  else
    acc_fail "start ${name}, supervised: the usage names it not"
  fi
}
started() { # <what> <sandbox-id> <name> <counter> <more than>
  if await_supervised "$2" "$3" "(e.get(\"$4\") or 0) > $5" 60; then
    acc_pass "$1"
  else
    acc_fail "$1: $(supervised "$2" "$3" 'e')"
  fi
}
start_supervised "${id}" flaky --restart on-failure -- sh -c 'sleep 1; exit 3'
# Nothing listens on the port, so every check fails.
start_supervised "${id}" hung --restart always --liveness tcp:8099 --liveness-period-ms 1000 \
  -- sh -c 'sleep 3600'
started "a failing command is started again" "${id}" flaky restarts 0
acc_expect "its last end is its exit" "3 False" \
  "$(supervised "${id}" flaky 'str(e["last_end"]["exit_code"]) + " " + str(e["last_end"]["liveness"])')"
started "a command whose check fails is ended" "${id}" hung liveness_kills 0
started "and started again" "${id}" hung restarts 0
kills="$(supervised "${id}" hung 'e["liveness_kills"]')"
restarts="$(supervised "${id}" flaky 'e["restarts"]')"
succeeds "pause ${id}" tenant pause "${id}"
succeeds "resume ${id}" tenant resume "${id}"
[[ "${kills}" =~ ^[0-9]+$ ]] || kills=0
[[ "${restarts}" =~ ^[0-9]+$ ]] || restarts=0
started "a resumed guest goes on with its liveness checks" "${id}" hung liveness_kills "${kills}"
started "a resumed guest goes on starting a failing command again" "${id}" flaky restarts "${restarts}"

acc_note "5. the node's check of the agent"
read -r pid _ <<< "$(vmm_pid "${id}")"
if [[ "${pid:-}" =~ ^[0-9]+$ ]]; then
  kill -STOP "${pid}"
  if await_usage "${id}" '(j.get("agent_unresponsive_since_ms") or 0) > 0' 60; then
    acc_pass "a stopped VMM's agent is reported unresponsive within 60 s"
  else
    acc_fail "a stopped VMM's agent is not reported unresponsive within 60 s"
  fi
  # The node reports and ends nothing: a node that kills an unresponsive guest fails here.
  if [[ -d "/proc/${pid}" ]]; then
    acc_pass "the VMM ${pid} still runs: nothing ended it"
  else
    acc_fail "the node ended the VMM ${pid} its agent stopped answering in"
  fi
  kill -CONT "${pid}" 2>/dev/null
  if await_usage "${id}" '"agent_unresponsive_since_ms" not in j' 60; then
    acc_pass "agent_unresponsive_since_ms is gone within 60 s of the VMM continuing"
  else
    acc_fail "agent_unresponsive_since_ms stays 60 s after the VMM continued"
  fi
  succeeds "an exec answers after the VMM continued" tenant exec "${id}" -- true
else
  acc_fail "no owner manifest names ${id}: its VMM cannot be stopped"
fi
[[ -n "${id}" ]] && succeeds "delete ${id}" tenant delete "${id}"

acc_note "6. the memory guard"
create_request "a 512 MiB boot with diagnostics" "${boot_request}"
guarded="${created}"
# The guard's thread is agentrun-agent-guard; the kernel keeps a thread's name as its first 15
# bytes. Its nice value is field 19 of that task's stat, not the agent's main thread's.
acc_expect "the guard's thread runs at nice" -20 "$(in_guest "${guarded}" \
  'for t in /proc/1/task/*; do case "$(cat "$t/comm" 2>/dev/null)" in agentrun-agent-*) cut -d" " -f19 "$t/stat"; exit 0;; esac; done; echo absent')"
acc_expect "a child of an exec runs at nice" 0 "$(in_guest "${guarded}" 'cut -d" " -f19 /proc/self/stat')"

# The rescue: memory no process holds, so the kernel's OOM killer finds nothing worth ending. The
# guest's own /dev/shm is capped and /tmp is on the disk, so the workload mounts its own tmpfs,
# as a tenant may. The write may itself be ended: the drill asks only what follows.
base="$(memory_max "${guarded}")"
acc_note "the workload's base limit: ${base} bytes"
in_guest "${guarded}" 'mkdir -p /mnt/guard && mount -t tmpfs -o size=600m tmpfs /mnt/guard && dd if=/dev/zero of=/mnt/guard/fill bs=1M count=520 2>/dev/null; true' \
  >> "${report_dir}/cli.log"
if await_guest "${guarded}" 30; then
  acc_pass "the agent answers within 30 s of 520 MiB written to a 600 MiB tmpfs"
else
  acc_fail "the agent does not answer within 30 s of 520 MiB written to a 600 MiB tmpfs"
fi
if [[ "${base}" =~ ^[0-9]+$ ]]; then
  raised="$(await_limit "${guarded}" -gt "${base}" 15)"
  if [[ "${raised}" =~ ^[0-9]+$ ]] && (( raised > base )); then
    acc_pass "the guard raised the workload's limit into the reserve (${raised} > ${base})"
  else
    acc_fail "the workload's limit is '${raised}', not above its base ${base}"
  fi
  in_guest "${guarded}" 'umount /mnt/guard' >> "${report_dir}/cli.log"
  acc_expect "the limit comes back to its base within 30 s of the unmount" "${base}" \
    "$(await_limit "${guarded}" -eq "${base}" 30)"
else
  acc_fail "the workload's base limit reads '${base}'"
fi

# The early kill: file pages churning at the limit end the largest process before the kernel
# would.
start_churn "${guarded}"
if await_usage "${guarded}" 'any(k["scope"] == "early" and k["process"] == "dd" for k in j["guest"]["recent_oom_kills"])' 90; then
  acc_pass "churn at the limit gives an early kill of dd within 90 s"
else
  acc_fail "churn at the limit gives no early kill of dd within 90 s"
fi
sandbox_diagnostics "${guarded}" > "${report_dir}/guard-diagnostics.json"
sandbox_usage "${guarded}" > "${report_dir}/guard-usage.json"
succeeds "the agent answers after the early kill" tenant exec "${guarded}" -- true
[[ -n "${guarded}" ]] && succeeds "delete ${guarded}" tenant delete "${guarded}"
nf_reap

# The guard told to end nothing: longer than it took to end the same load above, no early kill,
# and a stored sample that proves the setting reached the guest.
create_request "a 512 MiB boot whose guard ends nothing" \
  '{"source": {"kind": "boot", "template": "acceptance", "vcpus": 1, "mem_mib": 512}, "diagnostics": {"enabled": true}, "memory_guard": {"early_kill": false}}'
unguarded="${created}"
start_churn "${unguarded}"
sleep 15
acc_expect "a guard told to end nothing made no early kill" True "$(sandbox_usage "${unguarded}" \
  | pick 'not any(k.get("scope") == "early" for k in j["guest"].get("recent_oom_kills", []))')"
acc_expect "a stored sample's guard.early_kill is False" True "$(sandbox_diagnostics "${unguarded}" \
  | pick 'any(s["sample"]["guard"]["early_kill"] is False for s in j["samples"])')"
# The kernel ends the one process that holds the memory by itself: the guard, which may end
# nothing here, sees that there is one, and gives none of its reserve away.
answer="$(oom_exec "${unguarded}" 'exec tail /dev/zero')"
printf '%s\n' "${answer}" >> "${report_dir}/cli.log"
acc_expect "the kernel ends a process that the guard may not" True "$(pick 'j["oom_killed"]' <<< "${answer}")"
sleep 3
acc_expect "and the guard gave nothing of its reserve for it" 0 "$(sandbox_diagnostics "${unguarded}" \
  | pick 'max(s["sample"]["guard"]["rescues"] for s in j["samples"])')"
sandbox_diagnostics "${unguarded}" > "${report_dir}/unguarded-diagnostics.json"
sandbox_usage "${unguarded}" > "${report_dir}/unguarded-usage.json"
[[ -n "${unguarded}" ]] && succeeds "delete ${unguarded}" tenant delete "${unguarded}"
nf_reap

acc_note "7. diagnostics"
create_request "a 512 MiB boot with diagnostics, below its watermark" "${boot_request}"
sampled="${created}"
sleep 8
acc_expect "a guest below its watermark stores nothing" 0 \
  "$(sandbox_diagnostics "${sampled}" | pick 'len(j["samples"])')"
acc_expect "the recorder's thread agentrun-diagno runs" yes "$(in_guest "${sampled}" \
  'if cat /proc/1/task/*/comm 2>/dev/null | grep -q "^agentrun-diagno"; then echo yes; else echo no; fi')"
in_guest "${sampled}" 'dd if=/dev/zero bs=350M count=1 2>/dev/null | sleep 8' >> "${report_dir}/cli.log"
if await_samples "${sampled}" 'len(j["samples"]) > 0' 30; then
  acc_pass "a 350 MiB load stores samples within 30 s"
else
  acc_fail "a 350 MiB load stores no sample within 30 s"
fi
samples_now="$(sandbox_diagnostics "${sampled}")"
acc_expect "some sample's top names dd" True \
  "$(pick 'any(p["comm"] == "dd" for s in j["samples"] for p in s["sample"]["top"])' <<< "${samples_now}")"
acc_expect "every sample counts its online CPUs" True \
  "$(pick 'len(j["samples"]) > 0 and all(s["sample"]["online_cpus"] > 0 for s in j["samples"])' <<< "${samples_now}")"
# A sample keeps what the sandbox was sold as.
acc_expect "a sample's instance: mem_mib class template_ref" "512 latency_sensitive acceptance" \
  "$(pick '" ".join(str(j["samples"][-1]["instance"][k]) for k in ("mem_mib", "class", "template_ref"))' <<< "${samples_now}")"
# Back below the watermark: two drains, then no new sample.
sleep 5
count_before="$(sandbox_diagnostics "${sampled}" | pick 'len(j["samples"])')"
sleep 8
acc_expect "back below the watermark, the stored samples stay" "${count_before}" \
  "$(sandbox_diagnostics "${sampled}" | pick 'len(j["samples"])')"
oom_exec "${sampled}" 'exec tail /dev/zero' >> "${report_dir}/cli.log"
if await_samples "${sampled}" 'any(s["sample"]["trigger"] == "event" and len(s["sample"]["kills"]) > 0 for s in j["samples"])' 30; then
  acc_pass "an OOM kill stores an event sample with its kills"
else
  acc_fail "an OOM kill stores no event sample with kills within 30 s"
fi
[[ -n "${sampled}" ]] && succeeds "delete ${sampled}" tenant delete "${sampled}"
# agentrund has no offline reader: the route answers from the node's file.
acc_expect "after the delete the node's route still answers from its file" True \
  "$(sandbox_diagnostics "${sampled}" | pick 'len(j["samples"]) > 0')"
create_request "a boot with diagnostics at watermark 0" \
  '{"source": {"kind": "boot", "template": "acceptance", "vcpus": 1, "mem_mib": 512}, "diagnostics": {"enabled": true, "watermark_percent": 0}}'
quiet="${created}"
if await_samples "${quiet}" 'len(j["samples"]) > 0' 10; then
  acc_pass "at watermark 0 a quiet guest records at once"
else
  acc_fail "at watermark 0 a quiet guest stored no sample within 10 s"
fi
[[ -n "${quiet}" ]] && succeeds "delete ${quiet}" tenant delete "${quiet}"
