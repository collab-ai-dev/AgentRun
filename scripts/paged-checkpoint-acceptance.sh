#!/usr/bin/env bash
# Paged checkpoints, end to end, on one standalone node with real guests.
#
# A guest's memory is checkpointed, published, released (so the node forgets its own copy) and
# restored through a device of the remote process; that process then dies, and then hangs, under
# the restored guest; online snapshots are taken while the guest gives memory back; the guest
# checkpoints over a longer chain, which is published and restored again. With --layered the
# flat memory image's steps follow: its leases, its filled parts, a lost image, parallel
# restores, a restore with the remote process down and the origin gone, and disk pressure. After
# every one of these the guest must read back, byte for byte, what it wrote.
#
# A failed step is recorded and the run goes on to its teardown (no `set -e`); only a missing
# precondition stops it early. The last line of summary.txt is the verdict, and the exit status is
# 1 when any step failed. A run that ends before its last requested step fails even when no step
# said so.
#
# Environment beyond the library's: ACC_NODE_LOG (the control process's log filter).
set -uo pipefail
export LC_ALL=C
# The node's processes colour their output by default, which puts escape sequences between a
# field's name and its value and breaks every key=value read of their logs below.
export NO_COLOR=1
cd "$(dirname "$0")/.." || exit 2

usage() {
  cat <<'USAGE'
usage: scripts/paged-checkpoint-acceptance.sh --image FILE --mount DIR [options]

  --image FILE               scratch filesystem image to create; must not exist
  --mount DIR                where it is mounted: absent or empty, at most 37 bytes
  --firecracker BINARY       the prepared Firecracker                   [$AGENTRUN_FIRECRACKER]
  --kernel VMLINUX           the prepared guest kernel                  [$AGENTRUN_KERNEL]
  --tools IMAGE              the tools drive, <IMAGE>.manifest beside it [$AGENTRUN_TOOLS]
  --rootfs IMAGE             the template's plain ext4 image            [$AGENTRUN_ROOTFS]
  --probe-v4 HOST:PORT       a reachable TCP endpoint                   [$AGENTRUN_PROBE_V4]
  --probe-v6 [ADDR]:PORT     a reachable TCP endpoint                   [$AGENTRUN_PROBE_V6]
  --dns-resolver ADDR:PORT   a resolver over UDP and TCP                [$AGENTRUN_DNS_RESOLVER]
  --size SIZE                scratch filesystem size                    [16G]
  --port-base PORT           first loopback port; three are used        [2693 + 1000 x slot]
  --report-dir DIR           summary, logs and configuration            [a new /tmp directory]
  --no-build                 use the release binaries as they are
  --snapshot-mode MODE       soft-dirty (KVM's dirty log) or anon (resident pages; refused while
                             swap is active)                            [soft-dirty]
  --memory-backend device    how a restore pages its memory; device is the only value
  --cloud-hv BINARY          run the node on Cloud Hypervisor; forces --snapshot-mode anon
  --cloud-hv-kernel KERNEL   the guest kernel of Cloud Hypervisor's recipe; required with --cloud-hv
  --layered                  the first sandbox restores the template's startup checkpoint, and the
                             flat memory image's steps follow the paged ones
  --kill-in-capture          also kill the control process inside four captures (needs cc)
USAGE
}

for argument in "$@"; do
  case "${argument}" in -h | --help) usage; exit 0 ;; esac
done

# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh || { echo "scripts/acceptance-lib.sh does not load" >&2; exit 2; }
# shellcheck source=scripts/acceptance-env.sh
source scripts/acceptance-env.sh || { echo "scripts/acceptance-env.sh does not load" >&2; exit 2; }

bad_usage() { usage >&2; exit 2; }
value_follows() { (( $1 >= 2 )) || bad_usage; }

image="" mount_dir="" size="16G" port_base="" report_dir="" build=1
firecracker="${AGENTRUN_FIRECRACKER:-}" kernel="${AGENTRUN_KERNEL:-}" tools="${AGENTRUN_TOOLS:-}"
rootfs="${AGENTRUN_ROOTFS:-}" probe_v4="${AGENTRUN_PROBE_V4:-}" probe_v6="${AGENTRUN_PROBE_V6:-}"
dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
snapshot_mode="soft-dirty" memory_backend="device" cloud_hv="" cloud_hv_kernel=""
layered=0 kill_in_capture=0

while (( $# )); do
  case "$1" in
    --image) value_follows $#; image="$2"; shift 2 ;;
    --mount) value_follows $#; mount_dir="$2"; shift 2 ;;
    --firecracker) value_follows $#; firecracker="$2"; shift 2 ;;
    --kernel) value_follows $#; kernel="$2"; shift 2 ;;
    --tools) value_follows $#; tools="$2"; shift 2 ;;
    --rootfs) value_follows $#; rootfs="$2"; shift 2 ;;
    --probe-v4) value_follows $#; probe_v4="$2"; shift 2 ;;
    --probe-v6) value_follows $#; probe_v6="$2"; shift 2 ;;
    --dns-resolver) value_follows $#; dns_resolver="$2"; shift 2 ;;
    --size) value_follows $#; size="$2"; shift 2 ;;
    --port-base) value_follows $#; port_base="$2"; shift 2 ;;
    --report-dir) value_follows $#; report_dir="$2"; shift 2 ;;
    --no-build) build=0; shift ;;
    --snapshot-mode) value_follows $#; snapshot_mode="$2"; shift 2 ;;
    --memory-backend) value_follows $#; memory_backend="$2"; shift 2 ;;
    --cloud-hv) value_follows $#; cloud_hv="$2"; shift 2 ;;
    --cloud-hv-kernel) value_follows $#; cloud_hv_kernel="$2"; shift 2 ;;
    --layered) layered=1; shift ;;
    --kill-in-capture) kill_in_capture=1; shift ;;
    *) bad_usage ;;
  esac
done

# A restore pages its memory through a device; no other backend is offered.
[[ ${memory_backend} == device ]] || bad_usage
case "${snapshot_mode}" in soft-dirty | anon) ;; *) bad_usage ;; esac
# Cloud Hypervisor cannot boot the Firecracker recipe's kernel: the two come together.
if [[ -n ${cloud_hv} || -n ${cloud_hv_kernel} ]] && [[ -z ${cloud_hv} || -z ${cloud_hv_kernel} ]]; then
  bad_usage
fi

acc_slot_claim 1
port_base="${port_base:-$(acc_slot_port 2693)}"
for required in "${image}" "${mount_dir}" "${firecracker}" "${kernel}" "${tools}" "${rootfs}" \
  "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  [[ -n ${required} ]] || bad_usage
done
[[ ${port_base} =~ ^[0-9]+$ ]] && (( port_base > 0 && port_base + 2 < 65536 )) || bad_usage
# Guests are restored over memory backings, whose listeners are the deepest sockets the node
# binds: a unix socket path holds 107 bytes.
if (( ${#mount_dir} > 37 )); then
  echo "--mount ${mount_dir}: at most 37 bytes" >&2
  bad_usage
fi
acc_args_checked

if [[ -n ${cloud_hv} ]]; then
  # Cloud Hypervisor runs with full or anon captures only; this drill takes anon.
  snapshot_mode="anon"
  export ACC_TEMPLATE_BACKEND="cloud-hv"
fi

report_dir="${report_dir:-$(mktemp -d /tmp/paged-checkpoint-acceptance.XXXXXX)}"
acc_report_init "${report_dir}"

node_port="${port_base}"
ingress_port=$((port_base + 1))
endpoint="http://127.0.0.1:${node_port}"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"
secrets="${mount_dir}/secrets"
config_dir="${mount_dir}/config"
node_toml="${config_dir}/node.toml"
data="${mount_dir}/node"
artifacts="${mount_dir}/artifacts"
origin="${mount_dir}/origin"
run_dir="${mount_dir}/run"
ops="${report_dir}/operations"
cli_log="${report_dir}/cli.log"
node_log="${report_dir}/node.log"
remote_log="${report_dir}/remote.log"
node_log_filter="${ACC_NODE_LOG:-agentrun=info,agentrun_node::entry::flat_build=debug,agentrun_node::subsystems::local=debug,warn}"
id_pattern='ar1-[0-9a-z]{8}-[0-9a-z]{25}-[0-9a-z]{8}'
template_mib=512
# The file names a checkpoint's assertions read: the backend decides them.
if [[ -n ${cloud_hv} ]]; then
  own_memory_file="memory-ranges"
  manifest_file="sandbox-manifest.json"
else
  own_memory_file="memory.diff"
  manifest_file="manifest.json"
fi
shim="" kill_flag="${mount_dir}/kill-at-publication.flag"
stopped_pager=""
completed=0
rewrites=0

host_tools=(curl jq openssl python3 fuser ss mount fallocate)
(( kill_in_capture )) && host_tools+=(cc)
acc_require_host "${host_tools[@]}"
acc_require_agentrun_runtime "${firecracker}" "${kernel}"
firecracker="${ACC_FIRECRACKER}"
kernel="${ACC_KERNEL}"
vmm_binaries=("${firecracker}")
if [[ -n ${cloud_hv} ]]; then
  acc_require_cloud_hypervisor "${cloud_hv}" "${cloud_hv_kernel}"
  cloud_hv="$(readlink -f "${cloud_hv}")"
  cloud_hv_kernel="$(readlink -f "${cloud_hv_kernel}")"
  vmm_binaries+=("${cloud_hv}")
fi
acc_require_file "--tools" "${tools}"
acc_require_file "--rootfs" "${rootfs}"
if [[ ${snapshot_mode} == anon ]] && (( $(wc -l < /proc/swaps) > 1 )); then
  acc_die "anon captures read resident pages and are refused while swap is active (see /proc/swaps)"
fi
for port in "${node_port}" "${ingress_port}" "$((port_base + 2))"; do
  acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
done
for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  acc_reachable "${target}" || acc_die "${target} is not reachable; creates would be refused"
done

if (( build )); then
  cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-cli \
    > "${report_dir}/build.log" 2>&1 \
    || acc_die "release build failed: $(tail -n 3 "${report_dir}/build.log")"
fi

# ---------------------------------------------------------------------------------------------
# Talking to the node.

cli() { # <token-file> <arguments...>
  local token="$1"
  shift
  "${bin}/agentrun" --endpoint "${endpoint}" --token-file "${token}" "$@"
}
tenant() { cli "${secrets}/tenant-token" sandbox "$@"; }
# The node's own template routes, as the admin credential: the CLI's template commands speak to
# an API server's routes, which a standalone node does not serve.
admin() { # <method> <path> [JSON body]
  curl -sS --fail-with-body -X "$1" -H "Authorization: Bearer $(cat "${secrets}/admin-token")" \
    -H "content-type: application/json" ${3:+--data "$3"} "${endpoint}$2"
}
# The node's control routes, as the control credential. The CLI has none of them.
control() { # <method> <path> [JSON body]
  curl -sS --fail-with-body --max-time 900 -X "$1" \
    -H "Authorization: Bearer $(cat "${secrets}/control-token")" \
    -H "content-type: application/json" ${3:+--data "$3"} "${endpoint}$2"
}
sandbox_id() { grep -oE "${id_pattern}" | head -1; }
succeeds() { # <description> <command...>
  local description="$1"
  shift
  if "$@" >> "${cli_log}" 2>&1; then acc_pass "${description}"; else acc_fail "${description}"; fi
}
# The CLI has no fork command.
fork() { # <sandbox-id> <count>
  curl -sS --fail-with-body -X POST -H "Authorization: Bearer $(cat "${secrets}/tenant-token")" \
    -H "Idempotency-Key: $(acc_uuid_v7)" -H "content-type: application/json" \
    --data "{\"count\": $2}" "${endpoint}/v1/sandboxes/$1:fork"
}

# The tenant's verbs as this drill names them. `create <template> --boot --mem-mib N` boots and
# never takes warm stock (this node requires vCPUs beside memory); `create <template>` restores
# the template's startup checkpoint. Prints the new sandbox's ID.
create() { # <template> [--boot --mem-mib N]
  local template="$1" out
  shift
  if [[ ${1:-} == --boot ]]; then
    out=$(tenant create --template "${template}" --warm never --vcpus 2 --mem-mib "$3" 2>&1)
  else
    out=$(tenant create --template "${template}" --startup 2>&1)
  fi
  printf '%s\n' "${out}" >> "${cli_log}"
  printf '%s\n' "${out}" | sandbox_id
}
kill_sandbox() { # <sandbox>
  [[ -n ${1:-} ]] || return 0
  tenant delete "$1" >> "${cli_log}" 2>&1 || acc_note "the delete of $1 answered an error (see cli.log)"
}
# A node that restarted refuses a sandbox it is still settling with a retryable answer, even once
# an operation that ran through the restart reads as sealed; the CLI exits 75 for it.
tenant_settled() { # <sandbox verb arguments...>
  local i status=0
  for ((i = 0; i < 30; i++)); do
    tenant "$@" >> "${cli_log}" 2>&1
    status=$?
    (( status == 75 )) || return "${status}"
    sleep 1
  done
  return "${status}"
}
guest() { # <sandbox> <shell script>: runs the script in the guest; its output on stdout
  local sandbox="$1" script="$2" i status=0
  for ((i = 0; i < 30; i++)); do
    tenant exec "${sandbox}" -- sh -c "${script}" 2>> "${cli_log}"
    status=$?
    (( status == 75 )) || return "${status}"
    sleep 1
  done
  return "${status}"
}

# ---------------------------------------------------------------------------------------------
# Reading the node: metrics, records, logs.

node_metric() { # <family>: one unlabelled family of the control process's metrics
  curl -sS --max-time 10 -H "Authorization: Bearer $(cat "${secrets}/control-token")" \
    "${endpoint}/metrics" 2>/dev/null | awk -v name="$1" '$1 == name { printf "%.0f\n", $2; exit }'
}
node_metric_sum() { # <family>: the sum of a labelled family of the control process's metrics
  curl -sS --max-time 10 -H "Authorization: Bearer $(cat "${secrets}/control-token")" \
    "${endpoint}/metrics" 2>/dev/null \
    | awk -v name="$1{" 'index($1, name) == 1 { sum += $2; seen = 1 } END { if (seen) printf "%.0f\n", sum }'
}
remote_metric() { # <family>: one unlabelled family of the remote process's own listener
  curl -sS --max-time 10 "$(acc_metrics_url "${node_toml}" remote)/metrics" 2>/dev/null \
    | awk -v name="$1" '$1 == name { printf "%.0f\n", $2; exit }'
}
leases() { node_metric agentrun_flat_memory_leases; }
record_dirs() { # <kind>: how many record directories of that kind the data directory holds
  local count=0 dir
  for dir in "${data}/$1"/*/; do [[ -d ${dir} ]] && count=$((count + 1)); done
  echo "${count}"
}
# The remote process has one gauge of memory and disk backings together: one kind is the gauge
# less the record directories of the other.
memory_backings() {
  local total
  total=$(remote_metric agentrun_remote_backings)
  [[ -n ${total} ]] || return 1
  echo $((total - $(record_dirs root-backings)))
}
sandbox_backings() { # <sandbox>: the memory backings recorded for the sandbox
  local count=0 dir
  for dir in "${data}/memory-backings/$1"-*/; do [[ -d ${dir} ]] && count=$((count + 1)); done
  echo "${count}"
}
pager_pid() { # <sandbox>: the remote process serving the sandbox's memory
  local owner
  for owner in "${data}/memory-backings/$1"-*/pager.owner.json; do
    [[ -f ${owner} ]] && { jq -r '.pid // empty' "${owner}"; return 0; }
  done
  return 1
}
vmm_pid() { # <sandbox>: the VMM whose owner manifest names the sandbox
  local owner
  for owner in "${data}"/vms/*/owner.json; do
    [[ -f ${owner} ]] || continue
    if [[ $(jq -r '.owner_lease.sandbox_id // empty' "${owner}" 2>/dev/null) == "$1" ]]; then
      jq -r '.pid' "${owner}"
      return 0
    fi
  done
  return 1
}
vmm_pids() { # every live VMM the node's owner manifests name
  local owner pid
  for owner in "${data}"/vms/*/owner.json; do
    [[ -f ${owner} ]] || continue
    pid=$(jq -r '.pid // empty' "${owner}" 2>/dev/null)
    [[ -n ${pid} ]] && kill -0 "${pid}" 2>/dev/null && echo "${pid}"
  done
}
log_count() { # <log> <extended regular expression>
  acc_log_plain "$1" | grep -cE -- "$2" || true
}
keeper_ends() { log_count "${node_log}" "a keeper ended a run|a backing was lost; its run ends"; }
held_images() { # the image file of every flat memory image the node holds
  local entry dir name
  for entry in "${data}"/flat-memory/*/entry.json; do
    [[ -f ${entry} ]] || continue
    dir=$(dirname "${entry}")
    name=$(jq -r '.image // empty' "${entry}" 2>/dev/null)
    [[ -n ${name} && -f ${dir}/${name} ]] && echo "${dir}/${name}"
  done
}
held_count() { held_images | wc -l; }
# The node finds an image file gone at its next offer or lease of it, which is then a miss.
lose_images() { # <step>: deletes the image file of every flat memory image; the entries stay
  local image
  while read -r image; do
    [[ -n ${image} ]] || continue
    rm -f "${image:?}"
    acc_note "$1: deleted the image file ${image#"${data}"/flat-memory/}; its entry stays"
  done < <(held_images)
  return 0
}
await_value() { # <description> <expected> <seconds> <command...>: polls each second until it prints the value
  local description="$1" expected="$2" seconds="$3" got="" deadline
  shift 3
  deadline=$((SECONDS + seconds))
  while :; do
    got=$("$@")
    [[ ${got} == "${expected}" ]] && break
    (( SECONDS < deadline )) || break
    sleep 1
  done
  acc_expect "${description}" "${expected}" "${got}"
  [[ ${got} == "${expected}" ]]
}
restore_map() { # <sandbox>: how the node's last restore of the sandbox mapped its memory, as its line names it
  acc_log_plain "${node_log}" | grep -F "a restore's memory is mapped" | grep -F "$1" | tail -n 1 \
    | grep -oE 'memory="?[a-z+-]+' | tail -n 1 | sed -E 's/^memory="?//'
}
expect_restore_map() { # <description> <sandbox> <memory>: the node's line of its last restore of it names <memory>
  local description="$1" sandbox="$2" want="$3" got="" deadline=$((SECONDS + 10))
  while :; do
    got=$(restore_map "${sandbox}")
    [[ "${got}" == "${want}" ]] || (( SECONDS >= deadline )) && break
    sleep 0.5
  done
  acc_expect "${description}" "${want}" "${got:-no line}"
}
await_count_above() { # <description> <log> <pattern> <count> <seconds>: waits for more lines than <count>
  local description="$1" log="$2" pattern="$3" count="$4" seconds="$5" now deadline
  deadline=$((SECONDS + seconds))
  while :; do
    now=$(log_count "${log}" "${pattern}")
    if (( now > count )); then
      acc_pass "${description} (${now} lines, ${count} before)"
      return 0
    fi
    (( SECONDS < deadline )) || break
    sleep 1
  done
  acc_fail "${description}: no new line in ${seconds} s (${now} lines, ${count} before)"
  return 1
}

# ---------------------------------------------------------------------------------------------
# The pattern. Memory is a 160 MiB tmpfs holding 96 MiB of random bytes; the disk holds a 16 MiB
# pattern and a 24 MiB file that is never rewritten: the checkpoint captured it with its pages in
# the guest's page cache, and a checkpoint of a running guest must keep it whatever the guest
# frees afterwards.

pattern_script='mkdir -p /mnt/mem && (mountpoint -q /mnt/mem || mount -t tmpfs -o size=160m tmpfs /mnt/mem) && dd if=/dev/urandom of=/mnt/mem/pattern bs=1M count=96 2>/dev/null && dd if=/dev/urandom of=/root/pattern bs=1M count=16 2>/dev/null && dd if=/dev/urandom of=/root/cache.bin bs=1M count=24 2>/dev/null && sync && cat /root/cache.bin > /dev/null'

rewrite() { # <sandbox>: 8 MiB rewritten and 4 MiB appended in memory, 2 MiB rewritten on disk
  local n=$(((rewrites * 8) % 88))
  rewrites=$((rewrites + 1))
  succeeds "rewrite ${rewrites} of $1 (memory at ${n} MiB, disk at $((n % 12)) MiB)" guest "$1" \
    "dd if=/dev/urandom of=/mnt/mem/pattern bs=1M seek=${n} count=8 conv=notrunc 2>/dev/null && dd if=/dev/urandom bs=1M count=4 2>/dev/null >> /mnt/mem/pattern && dd if=/dev/urandom of=/root/pattern bs=1M seek=$((n % 12)) count=2 conv=notrunc 2>/dev/null && sync"
}
sums() { # <sandbox>: the sums of the whole of both patterns, as two words
  guest "$1" 'md5sum /mnt/mem/pattern /root/pattern' | awk '{ print $1 }' | xargs
}
cache_sum() { guest "$1" 'md5sum /root/cache.bin' | awk '{ print $1; exit }'; }
# An empty expectation is a step that never ran, not a match.
expect_sums() { # <description> <expected sums> <sandbox>
  local description="$1" expected="$2" actual
  if [[ $(wc -w <<< "${expected}") -ne 2 ]]; then
    acc_fail "${description}: no expectation to compare with (the step that takes it never ran)"
    return 1
  fi
  actual=$(sums "$3")
  acc_expect "${description}" "${expected}" "${actual}"
  [[ ${actual} == "${expected}" ]]
}
expect_all() { # <description> <expected sums> <sandbox>: both patterns and the never-rewritten file
  expect_sums "$1" "$2" "$3"
  if [[ -z ${cache_expected} ]]; then
    acc_fail "$1: no expectation of cache.bin (the step that takes it never ran)"
    return 1
  fi
  acc_expect "$1: cache.bin" "${cache_expected}" "$(cache_sum "$3")"
}

# ---------------------------------------------------------------------------------------------
# The node-control vocabulary: pause, online snapshot, publish, release, restore.

operation_digest() { # <verb> <operation>
  printf 'sha256:%s' "$(printf '%s:%s' "$1" "$2" | sha256sum | cut -d' ' -f1)"
}
mutation() { # <operation> <verb>
  jq -nc --arg request "$(acc_uuid_v7)" --arg operation "$1" \
    --arg digest "$(operation_digest "$2" "$1")" \
    '{request_id: $request, operation_id: $operation, operation_digest: $digest, tenant_id: "accept01"}'
}
# The drill publishes the checkpoint itself, under the artifact the node derives from the
# sandbox, the tenancy and this pause: the pause keeps it on the node.
pause_body() { # <operation>
  jq -nc --argjson mutation "$(mutation "$1" pause)" \
    '{mutation: $mutation, kind: "memory", retention: "node_local"}'
}
# A fork source's artifact is derived from its operation, and the node refuses any other.
fork_source_artifact() { # <operation>
  python3 - "$1" <<'PY'
import hashlib, sys

def field(b):
    return len(b).to_bytes(8, "big") + b

d = hashlib.sha256(
    field(b"agentrun-operation-artifact") + field(bytes.fromhex(sys.argv[1])) + field(b"fork-source")
).digest()
b = bytearray(d[:16])
b[6] = (d[6] & 0x0F) | 0x80
b[8] = (d[8] & 0x3F) | 0x80
print("art1-%s-%s" % ("accept01", b.hex()))
PY
}
fork_source_body() { # <operation> <artifact>
  jq -nc --argjson mutation "$(mutation "$1" fork-source)" --arg artifact "$2" \
    --arg plan "$(operation_digest child-plan "$1")" \
    '{mutation: $mutation, artifact_id: $artifact, fan_out: 0, child_plan_digest: $plan}'
}
# A restore on the same node keeps the sealed sandbox's tenant and node tag and takes a fresh id
# segment: a uuid7's 128 bits as 25 fixed-width base36 digits.
new_sandbox_id() { # <sealed sandbox>
  python3 - "$1" "$(acc_uuid_v7)" <<'PY'
import sys

old, uuid = sys.argv[1], sys.argv[2]
prefix, tenant, _, node = old.split("-")
n = int(uuid, 16)
digits = "0123456789abcdefghijklmnopqrstuvwxyz"
segment = "".join(digits[n // 36**i % 36] for i in reversed(range(25)))
print("-".join([prefix, tenant, segment, node]))
PY
}
await_phase() { # <operation> <phase> <out file>: the operation's disposition once it reads the phase
  local operation="$1" phase="$2" out="$3" i now=""
  for ((i = 0; i < 240; i++)); do
    if control GET "/internal/v1/operations/${operation}/disposition" > "${out}.part" 2>> "${cli_log}"; then
      now=$(jq -r '.phase // empty' "${out}.part" 2>/dev/null)
      if [[ ${now} == "${phase}" ]]; then
        mv "${out}.part" "${out}"
        return 0
      fi
      if [[ ${now} == failed ]]; then
        mv "${out}.part" "${out}"
        acc_fail "operation ${operation} failed: $(jq -c '.error' "${out}" 2>/dev/null)"
        return 1
      fi
    fi
    sleep 0.5
  done
  acc_fail "operation ${operation} did not read ${phase} within 120 s (last: ${now:-no answer})"
  return 1
}
note_operation() { # <label> <operation> <sandbox>
  printf '%s\n' "$2" > "${ops}/$1.operation"
  printf '%s\n' "$3" > "${ops}/$1.sandbox"
}
pause_sealed() { # <label> <sandbox>: a memory pause kept on the node, its disposition in the label's record
  local label="$1" sandbox="$2" operation
  operation=$(acc_uuid_v7)
  note_operation "${label}" "${operation}" "${sandbox}"
  if ! control POST "/internal/v1/sandboxes/${sandbox}:pause" "$(pause_body "${operation}")" \
    >> "${cli_log}" 2>&1; then
    acc_fail "${label}: the pause of ${sandbox} was refused (see cli.log)"
    return 1
  fi
  echo >> "${cli_log}"
  await_phase "${operation}" applied "${ops}/${label}.sealed.json" || return 1
  acc_pass "${label}: ${sandbox} paused, its checkpoint sealed"
}
# Its disposition is reshaped into a pause's, so that publish and restore read it the same way.
reshape_fork_source() { # <label>
  jq '. + {pause_sealed: {artifact: .fork_source_sealed.artifact}}' "${ops}/$1.disposition.json" \
    > "${ops}/$1.sealed.json"
}
online_snapshot() { # <label> <sandbox>: a snapshot the guest runs on through
  local label="$1" sandbox="$2" operation artifact
  operation=$(acc_uuid_v7)
  artifact=$(fork_source_artifact "${operation}")
  note_operation "${label}" "${operation}" "${sandbox}"
  if ! control POST "/internal/v1/sandboxes/${sandbox}:fork-source" \
    "$(fork_source_body "${operation}" "${artifact}")" >> "${cli_log}" 2>&1; then
    acc_fail "${label}: the online snapshot of ${sandbox} was refused (see cli.log)"
    return 1
  fi
  echo >> "${cli_log}"
  await_phase "${operation}" applied "${ops}/${label}.disposition.json" || return 1
  reshape_fork_source "${label}"
  acc_pass "${label}: an online snapshot of ${sandbox} sealed"
}
# A capture that kills the control process as it publishes the snapshot: after the VMM wrote the
# guest's dirty pages and cleared its record of them, before the snapshot is renamed into place.
# Recovery must run the capture again under the same operation.
capture_killed() { # <label> <sandbox> <action> <body> <operation>
  local label="$1" sandbox="$2" action="$3" body="$4" operation="$5" pid i request
  pid=$(cat "${run_dir}/node.pid" 2>/dev/null)
  if [[ -z ${pid} ]] || ! kill -0 "${pid}" 2>/dev/null; then
    acc_fail "${label}: no live control process to kill"
    return 1
  fi
  note_operation "${label}" "${operation}" "${sandbox}"
  touch "${kill_flag}"
  control POST "/internal/v1/sandboxes/${sandbox}:${action}" "${body}" >> "${cli_log}" 2>&1 &
  request=$!
  for ((i = 0; i < 240; i++)); do
    kill -0 "${pid}" 2>/dev/null || break
    sleep 0.25
  done
  wait "${request}" 2>/dev/null
  echo >> "${cli_log}"
  if kill -0 "${pid}" 2>/dev/null; then
    acc_fail "${label}: the control process outlived the capture"
  elif [[ -e ${kill_flag} ]]; then
    acc_fail "${label}: the control process died but the flag survived: something else killed it"
  else
    acc_pass "${label}: the control process died inside the capture"
  fi
  rm -f "${kill_flag:?}"
  kill -0 "${pid}" 2>/dev/null || start_node
  await_phase "${operation}" applied "${ops}/${label}.disposition.json" || return 1
  acc_pass "${label}: recovery ran the capture again under its operation"
}
pause_killed() { # <label> <sandbox>
  local operation
  operation=$(acc_uuid_v7)
  capture_killed "$1" "$2" pause "$(pause_body "${operation}")" "${operation}" || return 1
  cp "${ops}/$1.disposition.json" "${ops}/$1.sealed.json"
}
online_snapshot_killed() { # <label> <sandbox>
  local operation
  operation=$(acc_uuid_v7)
  capture_killed "$1" "$2" fork-source \
    "$(fork_source_body "${operation}" "$(fork_source_artifact "${operation}")")" "${operation}" \
    || return 1
  reshape_fork_source "$1"
}
publish() { # <label>: the label's checkpoint, published to the node's origin
  local label="$1" artifact operation body i phase=""
  artifact=$(jq -r '.pause_sealed.artifact.artifact_id // empty' "${ops}/${label}.sealed.json" 2>/dev/null)
  operation=$(cat "${ops}/${label}.operation" 2>/dev/null)
  if [[ -z ${artifact} || -z ${operation} ]]; then
    acc_fail "${label}: no sealed artifact to publish"
    return 1
  fi
  body=$(jq -nc --arg operation "${operation}" '{operation_id: $operation, fence: 1}')
  for ((i = 0; i < 600; i++)); do
    if control PUT "/internal/v1/artifacts/${artifact}/publication" "${body}" \
      > "${ops}/${label}.publication.part" 2>> "${cli_log}"; then
      phase=$(jq -r '.phase // empty' "${ops}/${label}.publication.part" 2>/dev/null)
      case "${phase}" in
        published)
          mv "${ops}/${label}.publication.part" "${ops}/${label}.published.json"
          acc_pass "${label}: published (${artifact})"
          return 0
          ;;
        failed | cancelled)
          mv "${ops}/${label}.publication.part" "${ops}/${label}.published.json"
          acc_fail "${label}: the publication ended ${phase}: $(jq -c '.failure' "${ops}/${label}.published.json")"
          return 1
          ;;
      esac
      # A blocked step waits for an operator: nothing this drill does will move it.
      if [[ $(jq -r '.failure.class // empty' "${ops}/${label}.publication.part" 2>/dev/null) == blocked ]]; then
        acc_fail "${label}: the publication is blocked while ${phase}: $(jq -r '.failure.reason' "${ops}/${label}.publication.part")"
        return 1
      fi
    fi
    sleep 1
  done
  acc_fail "${label}: not published within 600 s (last phase: ${phase:-no answer})"
  return 1
}
# The node forgets its own copy, so what follows reads only what a node that never saw the
# checkpoint could.
release() { # <label>
  local artifact answer
  artifact=$(jq -r '.pause_sealed.artifact.artifact_id // empty' "${ops}/$1.sealed.json" 2>/dev/null)
  answer=$(control POST "/internal/v1/artifacts/${artifact}:release" '{"tenant_id": "accept01"}' 2>> "${cli_log}")
  printf '%s\n' "${answer}" >> "${cli_log}"
  acc_expect "$1: the node releases its own copy" "true" "$(jq -r '.dropped' <<< "${answer}" 2>/dev/null)"
}
# The node answers a restore once the sandbox runs and keeps no disposition of it: the answer is
# the outcome, an error is its body. The tenant archives where the checkpoint was published, so
# the node never deletes the restored sandbox's checkpoints to free disk. Times are Unix ms.
restore_raw() { # <label> <rootfs JSON array>: prints the new sandbox's ID; fails on a refusal
  local label="$1" rootfs="$2" sealed="${ops}/$1.sealed.json" published="${ops}/$1.published.json"
  local old new operation body status answer
  [[ -s ${sealed} && -s ${published} ]] || return 1
  old=$(jq -r '.sandbox.sandbox_id // empty' "${sealed}")
  [[ -n ${old} ]] || return 1
  new=$(new_sandbox_id "${old}")
  operation=$(acc_uuid_v7)
  body=$(jq -nc --slurpfile sealed "${sealed}" --slurpfile published "${published}" \
    --arg request "$(acc_uuid_v7)" --arg operation "${operation}" \
    --arg digest "$(operation_digest restore "${operation}")" --arg execution "$(acc_uuid_v7)" \
    --argjson now "$(acc_now_ms)" --argjson rootfs "${rootfs}" '
    $sealed[0] as $s | $published[0] as $p | $s.sandbox as $r | $s.pause_sealed.artifact as $a |
    {request_id: $request, operation_id: $operation, operation_digest: $digest,
     tenant_id: $r.tenant_id, tenancy: "1", instance_uid: $r.owner.instance_uid,
     execution_id: $execution, resume_mode: "memory_restore",
     source: {kind: "ready", sealed: null, committed: null,
       ready: {artifact_id: $a.artifact_id, kind: "snapshot", manifest_digest: $p.manifest_digest,
               tenant_id: $a.tenant_id, compatibility_fingerprint: $a.compatibility_fingerprint,
               cpu_template: $a.cpu_template, restore_format: $a.restore_format,
               agent_wire: $a.agent_wire, memory_base: ($a.memory_base // null),
               boot_fingerprint: $a.boot_fingerprint,
               vcpus: $r.resources.vcpus, mem_mib: $r.resources.mem_mib,
               disk_mib: $r.resources.disk_mib, ready_revision: 1,
               object_url: $p.durable_location, object_access_expires_at: ($now + 3600000),
               memory_chain: $p.memory_chain, rootfs_chain: $p.rootfs_chain}},
     restore_spec: ($r | {template_ref, backend, cpu_template, resources, class, limits, labels,
                          effective_lifecycle, effective_network, created_at}),
     virt: "any", remote_memory: ["device"],
     rootfs: $rootfs,
     lease_expires_at: ($now + 3600000), expires_at: $r.expires_at,
     network_authority: {mandatory_epoch: ($r.effective_network.policy.mandatory_epoch // 0)},
     archive_target: "object_storage"}') || return 1
  answer="${ops}/${label}.restore.${new}.json"
  printf '%s\n' "${body}" > "${ops}/${label}.restore.${new}.request.json"
  status=$(curl -sS -o "${answer}" -w '%{http_code}' --max-time 900 -X POST \
    -H "Authorization: Bearer $(cat "${secrets}/control-token")" -H "content-type: application/json" \
    --data "${body}" "${endpoint}/internal/v1/sandboxes/${new}:restore" 2>> "${cli_log}")
  printf 'restore of %s as %s (rootfs %s): %s %s\n' "${label}" "${new}" "${rootfs}" "${status}" \
    "$(head -c 2000 "${answer}" 2>/dev/null)" >> "${cli_log}"
  [[ ${status} == 200 ]] || return 1
  printf '%s\n' "${new}"
}
restore() { # <label> [rootfs JSON array]: the restore must run; prints the new sandbox's ID
  local id
  if id=$(restore_raw "$1" "${2:-[\"served\", \"assembled\"]}"); then
    printf '%s\n' "${id}"
    return 0
  fi
  acc_fail "$1: the restore of its publication was refused: $(tail -n 1 "${cli_log}" | head -c 400)"
  return 1
}

checkpoint_dir() { # <label>: the directory the label's capture wrote
  local operation dir
  operation=$(cat "${ops}/$1.operation" 2>/dev/null)
  [[ -n ${operation} ]] || return 1
  for dir in "${data}"/snapshots/*"${operation}"/; do
    [[ -d ${dir} ]] && { echo "${dir%/}"; return 0; }
  done
  return 1
}
layered_form() { # <checkpoint dir>: its manifest says layered and its hold has the sealed layer
  local dir="$1" name
  name=$(basename "${dir}")
  [[ $(jq -r '.memory_form // empty' "${dir}/${manifest_file}" 2>/dev/null) == layered ]] \
    && [[ -e ${data}/deltas/holds/${name}/${name}.m.cow ]]
}
# The memory is a layer and not an image: no own diff, a base file, the layered form, and a base
# that is a link of the image its guest mapped (the empty base of its length, which allocates
# nothing) and never a hole over a device. The manifest leaves `remote_base` out when it is false.
layer_over_base() { # <label>
  local dir base
  if ! dir=$(checkpoint_dir "$1"); then
    acc_fail "$1: no checkpoint directory names its operation"
    return 1
  fi
  base="${dir}/memory.base"
  if [[ -e ${dir}/${own_memory_file} || ! -f ${base} ]] || ! layered_form "${dir}"; then
    acc_fail "$1: the checkpoint is no layer over a base ($(ls "${dir}" | tr '\n' ' '))"
    return 1
  fi
  if (( layered )); then
    if [[ $(jq -r '.remote_base // false' "${dir}/${manifest_file}") == false ]] \
      && (( $(stat -c %h "${base}") >= 2 )); then
      acc_pass "$1: a layer over the image its guest mapped (its base has $(stat -c %h "${base}") links)"
    else
      acc_fail "$1: the layer's base is not a link of the image its guest mapped (remote_base $(jq -r '.remote_base // false' "${dir}/${manifest_file}"), $(stat -c %h "${base}") links)"
      return 1
    fi
  elif [[ $(stat -c %b "${base}") == 0 ]]; then
    acc_pass "$1: a layer over a base that is a hole"
  else
    acc_fail "$1: the layer's base allocates $(stat -c %b "${base}") blocks; a hole was expected"
    return 1
  fi
}
published_object() { # <document digest>: the published object's file
  local digest="$1" path
  for path in "${artifacts}/published/objects/${digest}" "${artifacts}/published/objects/${digest#sha256:}"; do
    [[ -f ${path} ]] && { echo "${path}"; return 0; }
  done
  return 1
}
chain_depth() { # <label>: the generations of the published memory chain
  local digest object
  digest=$(jq -r '.memory_chain.document_digest // empty' "${ops}/$1.published.json" 2>/dev/null)
  object=$(published_object "${digest}") || { echo "none"; return 1; }
  jq '.generations | length' "${object}"
}

# ---------------------------------------------------------------------------------------------
# The node's processes.

start_node() {
  local -a environment=("RUST_LOG=${node_log_filter}")
  if (( kill_in_capture )); then
    environment+=("LD_PRELOAD=${shim}" "ACC_KILL_AT_PUBLICATION=${kill_flag}")
  fi
  acc_start_node node "${node_log}" env "${environment[@]}" "${bin}/agentrund" --config "${node_toml}"
  acc_wait_port "${node_port}" node 240 \
    || acc_die "the control process does not listen: $(tail -n 3 "${node_log}")"
  acc_wait_ready "${node_port}" node 240 \
    || acc_die "the control process does not serve: $(tail -n 3 "${node_log}")"
}
restart_node() { # [command to run while the node is down...]
  acc_stop_checked node
  if (( $# )); then "$@"; fi
  start_node
}
# A replacement is started only once the process it replaces is gone: a second remote process
# beside a live one would contend for the same backings.
start_remote() {
  local running i
  # The record holds the pid and its start time: the library reads it, and a pid another
  # process took since reads as none.
  running=$(_acc_pid_of node-remote 2>/dev/null)
  for ((i = 0; i < 40; i++)); do
    [[ -n ${running} ]] && kill -0 "${running}" 2>/dev/null || break
    sleep 0.25
  done
  if [[ -n ${running} ]] && kill -0 "${running}" 2>/dev/null; then
    acc_fail "the remote process ${running} still runs; no replacement is started beside it"
    return 1
  fi
  acc_start_remote node "${remote_log}" "${bin}/agentrund" "${node_toml}"
  if ! acc_wait_remote "${run_dir}" node-remote 120; then
    acc_fail "the remote process does not serve: $(tail -n 3 "${remote_log}")"
    return 1
  fi
}
await_replacement() { # <sandbox> <old pid>: a different live remote process serves its memory
  local sandbox="$1" old="$2" pid="" deadline=$((SECONDS + 60))
  while (( SECONDS < deadline )); do
    pid=$(pager_pid "${sandbox}")
    if [[ -n ${pid} && ${pid} != "${old}" ]] && kill -0 "${pid}" 2>/dev/null; then
      acc_pass "a replacement (${pid}) serves the memory of ${sandbox}, not ${old}"
      return 0
    fi
    sleep 1
  done
  acc_fail "no other live remote process serves the memory of ${sandbox} (it names ${pid:-none})"
  return 1
}
# A VMM maps a whole chain's device through a node of its own in its run directory, and a part's
# device through a descriptor the control process opened on the device's own node: its mappings
# name either, with the same device number as the pager's.
device_mapped() { # <block device>: whether some VMM maps a node with the device's number
  local rdev pid path node
  rdev=$(stat -L -c '%t:%T' "$1" 2>/dev/null) || return 1
  for pid in $(vmm_pids); do
    while read -r path; do
      for node in "/proc/${pid}/root${path}" "${path}"; do
        if [[ -b ${node} && $(stat -L -c '%t:%T' "${node}" 2>/dev/null) == "${rdev}" ]]; then
          acc_note "VMM ${pid} maps ${path}, device ${rdev}"
          return 0
        fi
      done
    done < <(awk '$6 ~ /^\// { print $6 }' "/proc/${pid}/maps" 2>/dev/null | sort -u)
  done
  return 1
}

# A ballast file takes the scratch filesystem to a fraction used; 0 removes it.
fill_to() { # <fraction>
  local ballast="${mount_dir}/ballast" size avail have want
  if [[ $1 == 0 ]]; then
    rm -f "${ballast:?}"
    return 0
  fi
  read -r size avail < <(df -B1 --output=size,avail "${mount_dir}" | tail -n 1)
  have=$(stat -c '%b %B' "${ballast}" 2>/dev/null | awk '{ print $1 * $2 }')
  want=$(awk -v s="${size}" -v a="${avail}" -v h="${have:-0}" -v f="$1" \
    'BEGIN { w = f * s - (s - a - h); printf "%.0f\n", (w > 0 ? w : 0) }')
  rm -f "${ballast:?}"
  if (( want > 0 )); then
    fallocate -l "${want}" "${ballast}" || acc_note "the ballast of ${want} bytes could not be allocated"
  fi
  acc_note "the scratch is $(df -B1 --output=size,avail "${mount_dir}" | tail -n 1 \
    | awk '{ printf "%.3f", 1 - $2 / $1 }') used (ballast ${want} bytes)"
}
pressured() { # <evicted bytes before>: the disk is, or was, above the eviction watermark
  local level evicted
  level=$(node_metric agentrun_disk_pressure)
  evicted=$(node_metric_sum agentrun_disk_evicted_bytes_total)
  [[ -n ${level} && ${level} != 0 ]] || [[ -n ${evicted} && ${evicted} != "$1" ]]
}

build_shim() {
  local source="${mount_dir}/kill-at-publication.c"
  shim="${mount_dir}/kill-at-publication.so"
  cat > "${source}" <<'C'
#define _GNU_SOURCE
#include <dlfcn.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/* Kills this process once for each time the flag file is made, removing the flag first, as it
   renames a snapshot's staging name into place. */
static void kill_at_publication(const char *from) {
  const char *flag = getenv("ACC_KILL_AT_PUBLICATION");
  size_t length;
  if (flag == NULL || from == NULL) return;
  length = strlen(from);
  if (strstr(from, "/snapshots/.") != NULL && length > 4 &&
      strcmp(from + length - 4, ".tmp") == 0 && unlink(flag) == 0)
    kill(getpid(), SIGKILL);
}

int rename(const char *from, const char *to) {
  static int (*real)(const char *, const char *);
  if (real == NULL) real = (int (*)(const char *, const char *))dlsym(RTLD_NEXT, "rename");
  kill_at_publication(from);
  return real(from, to);
}

int renameat(int from_dir, const char *from, int to_dir, const char *to) {
  static int (*real)(int, const char *, int, const char *);
  if (real == NULL) real = (int (*)(int, const char *, int, const char *))dlsym(RTLD_NEXT, "renameat");
  kill_at_publication(from);
  return real(from_dir, from, to_dir, to);
}

int renameat2(int from_dir, const char *from, int to_dir, const char *to, unsigned int flags) {
  static int (*real)(int, const char *, int, const char *, unsigned int);
  if (real == NULL)
    real = (int (*)(int, const char *, int, const char *, unsigned int))dlsym(RTLD_NEXT, "renameat2");
  kill_at_publication(from);
  return real(from_dir, from, to_dir, to, flags);
}
C
  cc -shared -fPIC -O2 -o "${shim}" "${source}" -ldl > "${report_dir}/shim.log" 2>&1 \
    || acc_die "the capture-killing shim does not build: $(tail -n 3 "${report_dir}/shim.log")"
}

# ---------------------------------------------------------------------------------------------
# The node file: the shipped example, edited key by key.

toml_ensure_table() { # <file> <table>: appends a table the example names only in a comment
  grep -qxF "[$2]" "$1" || printf '\n[%s]\n' "$2" >> "$1"
}
write_node_file() {
  local f="${node_toml}"
  cp deploy/agentrund.example.toml "${f}"
  acc_node_dirs "${f}" "${data}"
  acc_toml_set "${f}" node run_dir "\"${run_dir}\""
  acc_toml_set "${f}" api listen "\"127.0.0.1:${node_port}\""
  acc_toml_set "${f}" vmm.firecracker binary "\"$(readlink -f "${firecracker}")\""
  acc_toml_set "${f}" vmm.firecracker kernel "\"$(readlink -f "${kernel}")\""
  acc_toml_set "${f}" vmm tools_drive "\"$(readlink -f "${tools}")\""
  acc_toml_set "${f}" artifact_storage root "\"${artifacts}\""
  # The example's template names a root this node lacks.
  acc_toml_drop "${f}" template.artifacts
  acc_toml_set "${f}" network deny_always_file "\"${config_dir}/deny.always\""
  acc_toml_set "${f}" network.ingress listen "\"127.0.0.1:${ingress_port}\""
  acc_toml_set "${f}" network.ingress advertise "\"127.0.0.1:${ingress_port}\""
  acc_toml_set "${f}" network.ingress forwarded_metadata_key_file "\"${secrets}/ingress-forwarding-key\""
  acc_toml_set "${f}" network.native dns_resolver "\"${dns_resolver}\""
  acc_native_plane "${f}"
  acc_slot_node "${f}" node1
  acc_toml_set "${f}" network.probes ipv4_endpoint "\"${probe_v4}\""
  acc_toml_set "${f}" network.probes ipv6_endpoint "\"${probe_v6}\""
  acc_toml_set "${f}" auth admin_token_file "\"${secrets}/admin-token\""
  acc_toml_set "${f}" auth control_token_file "\"${secrets}/control-token\""
  acc_ticket_keys "${f}" "${secrets}"
  acc_toml_drop "${f}" auth.tenants
  # A scratch node on loopback: cleartext listeners, and every directory and file it writes or
  # reads on the scratch filesystem rather than the production host's.
  acc_toml_set "${f}" api advertise "\"127.0.0.1:${node_port}\""
  acc_toml_set "${f}" api transport '"loopback-cleartext"'
  acc_toml_drop "${f}" tls
  acc_toml_set "${f}" network.ingress transport '"loopback-cleartext"'
  acc_toml_drop "${f}" network.ingress.tls
  acc_toml_set "${f}" network internal_allow_file "\"${config_dir}/internal-allow.list\""
  acc_toml_set "${f}" network.audit file "\"${run_dir}/net/egress-audit.jsonl\""
  acc_toml_set "${f}" artifact_storage.origin root "\"${origin}\""
  acc_toml_set "${f}" hydration dirs "[\"${data}/hydrated\"]"
  acc_toml_set "${f}" remote_block sparse_cache_dir "\"${data}/sparse-chunks\""
  acc_toml_set "${f}" remote_block.range_provider enabled false
  # The disk the pressure steps fill is the data directory's own: no volumes of another host,
  # and the node's default share of it.
  acc_toml_drop "${f}" capacity.disk.volumes
  acc_toml_set "${f}" capacity.disk node_reserve_mib 0
  acc_toml_set "${f}" snapshot mode "\"${snapshot_mode}\""
  if [[ -n ${cloud_hv} ]]; then
    acc_toml_set "${f}" vmm backend '"cloud-hv"'
    toml_ensure_table "${f}" vmm.cloud_hv
    acc_toml_set "${f}" vmm.cloud_hv binary "\"${cloud_hv}\""
    acc_toml_set "${f}" vmm.cloud_hv kernel "\"${cloud_hv_kernel}\""
  fi
  cat >> "${f}" <<EOF

[[auth.tenants]]
name = "accept01"
token_file = "${secrets}/tenant-token"
EOF
  acc_overlay_template "${f}" acceptance "${mount_dir}/rootfs.ext4" "${mount_dir}" "${bin}" \
    || acc_die "cannot make the acceptance overlay template"
}

# ---------------------------------------------------------------------------------------------
# Teardown: the order is the contract.

teardown() {
  local staging="${data}/flat-memory/staging" unported
  [[ -n ${stopped_pager} ]] && kill -CONT "${stopped_pager}" 2>/dev/null
  # A bind the build may still hold.
  while mountpoint -q "${staging}" 2>/dev/null; do umount "${staging}" || break; done
  acc_stop_checked node
  # The guests first, then what served their memory: a device closed under a VM that still maps
  # it waits for the mapping.
  acc_kill_on_scratch "${vmm_binaries[@]}"
  acc_close_backings "${run_dir}"
  acc_stop_checked node-remote
  acc_stop_checked node-net
  [[ -d ${config_dir} ]] && cp -r "${config_dir}" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${vmm_binaries[@]}"
  acc_cgroup_tree_destroy "${node_log}"
  acc_native_net_destroy "${node_log}"
  # A step that dies silently cannot pass the drill.
  if (( completed == 0 && ${ACC_FAILURES:-0} == 0 )); then
    acc_fail "acceptance ended before all requested steps completed"
  fi
  acc_result "paged-checkpoint acceptance" "${report_dir}"
  exit $?
}

# ---------------------------------------------------------------------------------------------
# The steps, run top to bottom: a failed check fails the run and the steps after it still run. A
# step returns non-zero when it ends early; the run dies only where what follows has nothing to
# read (no published checkpoint, no restored guest).

first="" first_sums="" cache_expected="" restored="" restored5=""
third_sums="" fourth_sums="" fifth_sums=""
extra_guests=()

step_1() {
  acc_note "step 1: an image-backed checkpoint, published"
  local encoded
  if (( layered )); then
    # The CLI's template commands name an owner's template on a cell, not one this node's
    # configuration holds.
    if ! admin POST /v1/templates/acceptance/startup '{"vcpus": 2, "mem_mib": 512}' >> "${cli_log}" 2>&1; then
      acc_fail "step 1: the template's startup checkpoint is not built (see cli.log)"
      return 1
    fi
    echo >> "${cli_log}"
    acc_pass "step 1: the template's startup checkpoint is built"
    # A template of the node's configuration is never published, so it has no chain and no flat
    # memory image: the first image the node holds is the empty base a restore of a chain makes.
    first=$(create acceptance)
  else
    first=$(create acceptance --boot --mem-mib "${template_mib}")
  fi
  if [[ -z ${first} ]]; then
    acc_fail "step 1: the first sandbox is not created (see cli.log)"
    return 1
  fi
  acc_pass "step 1: ${first} runs"
  succeeds "step 1: the pattern is written" guest "${first}" "${pattern_script}"
  first_sums=$(sums "${first}")
  cache_expected=$(cache_sum "${first}")
  acc_note "step 1: the guest reads ${first_sums}, cache.bin ${cache_expected}"
  pause_sealed first "${first}" || return 1
  publish first || return 1
  if (( layered )); then
    encoded=$(log_count "${node_log}" "a checkpoint's memory layers are encoded over the chain of their base")
    if (( encoded >= 1 )); then
      acc_pass "step 1: the checkpoint's memory layers are encoded over the chain of their base"
    else
      acc_fail "step 1: no line says the checkpoint's memory layers were encoded over the chain of their base"
    fi
  fi
  release first || return 1
  # The publication of a checkpoint that holds its own image links that image as a flat memory
  # image, which outlives the release and which every restore would map with no device. Lost, it
  # is a miss: the restores below page the checkpoint's data through a device.
  (( layered )) || lose_images "step 1"
}

step_2() {
  (( kill_in_capture )) || return 0
  acc_note "step 2: a guest with memory of its own pauses through deaths of the control process"
  local cold before
  cold=$(create acceptance --boot --mem-mib "${template_mib}")
  if [[ -z ${cold} ]]; then
    acc_fail "step 2: the cold-booted guest is not created"
    return 1
  fi
  succeeds "step 2: the pattern is written" guest "${cold}" "${pattern_script}"
  before=$(sums "${cold}")
  # Its first pause writes a layer over the empty base.
  pause_killed cold-first "${cold}" || { kill_sandbox "${cold}"; return 1; }
  succeeds "step 2: it resumes from the layer its killed pause wrote" tenant_settled resume "${cold}"
  expect_sums "step 2: it reads back what it wrote before the pause that died" "${before}" "${cold}"
  # Resumed from that layer, its next pause writes one more over its local image.
  rewrite "${cold}"
  before=$(sums "${cold}")
  pause_killed cold-second "${cold}" || { kill_sandbox "${cold}"; return 1; }
  succeeds "step 2: it resumes again" tenant_settled resume "${cold}"
  expect_sums "step 2: it reads back what it wrote before the second pause that died" "${before}" "${cold}"
  kill_sandbox "${cold}"
}

# A page the source misses leaves the child reading what the parent held before it wrote the
# page; the child is compared against the parent's sums taken at fork time.
fork_reads_parent() { # <parent> <what>
  local parent="$1" what="$2" at_fork answer children child
  at_fork=$(sums "${parent}")
  answer=$(fork "${parent}" 1 2>> "${cli_log}")
  printf '%s\n' "${answer}" >> "${cli_log}"
  children=$(grep -oE "${id_pattern}" <<< "${answer}" | grep -vxF "${parent}" | sort -u)
  if [[ -z ${children} ]]; then
    acc_fail "step 3: a fork ${what} answered no child"
    return 0
  fi
  for child in ${children}; do
    expect_sums "step 3: a fork ${what} reads back every page its parent wrote" "${at_fork}" "${child}"
    kill_sandbox "${child}"
  done
}

step_3() {
  acc_note "step 3: forks of a running guest read back every page it wrote"
  local parent
  parent=$(create acceptance --boot --mem-mib "${template_mib}")
  if [[ -z ${parent} ]]; then
    acc_fail "step 3: the parent is not created"
    return 1
  fi
  succeeds "step 3: the pattern is written" guest "${parent}" "${pattern_script}"
  fork_reads_parent "${parent}" "after the write"
  rewrite "${parent}"
  fork_reads_parent "${parent}" "after a rewrite"
  fork_reads_parent "${parent}" "with nothing written since"
  # Restored from a file, the guest's pages are found by the VMM's page map, not KVM's dirty log.
  succeeds "step 3: a local pause" tenant pause "${parent}"
  succeeds "step 3: and a resume" tenant_settled resume "${parent}"
  rewrite "${parent}"
  fork_reads_parent "${parent}" "after a local pause, a resume and a rewrite"
  fork_reads_parent "${parent}" "after a local pause and resume with nothing written since"
  kill_sandbox "${parent}"
}

step_4() {
  acc_note "step 4: a larger guest keeps more runs before its pause merges them"
  local big before after planned runs merged
  big=$(create acceptance --boot --mem-mib 8192)
  if [[ -z ${big} ]]; then
    acc_fail "step 4: the 8192 MiB guest is not created"
    return 1
  fi
  succeeds "step 4: 192 MiB written into a 256 MiB tmpfs" guest "${big}" \
    'mkdir -p /mnt/big && (mountpoint -q /mnt/big || mount -t tmpfs -o size=256m tmpfs /mnt/big) && dd if=/dev/urandom of=/mnt/big/file bs=1M count=192 2>/dev/null && sync'
  pause_sealed big-first "${big}" || { kill_sandbox "${big}"; return 1; }
  succeeds "step 4: it resumes" tenant_settled resume "${big}"
  # One page in each 16 across 49,152 pages: 3,072 runs, each a page with 15 untouched on either
  # side, so no join of short gaps merges them.
  succeeds "step 4: one page in each 16 rewritten across 49,152 pages" guest "${big}" \
    'page=0; while [ $page -lt 49152 ]; do dd if=/dev/urandom of=/mnt/big/file bs=4096 seek=$page count=1 conv=notrunc 2>/dev/null || exit 1; page=$((page + 16)); done; sync'
  before=$(guest "${big}" 'md5sum /mnt/big/file' | awk '{ print $1; exit }')
  planned=$(log_count "${node_log}" "a memory layer's runs planned")
  pause_sealed big-second "${big}" || { kill_sandbox "${big}"; return 1; }
  runs=$(acc_log_plain "${node_log}" | grep -F "a memory layer's runs planned" \
    | sed -n "$((planned + 1))p" | grep -oE 'runs=[0-9]+' | head -n 1 | cut -d= -f2)
  # Past a 4 GiB guest's cap, within its own.
  if [[ -n ${runs} ]] && (( runs > 1024 && runs <= 2048 )); then
    acc_pass "step 4: the 8192 MiB guest's pause keeps ${runs} runs (more than 1024, at most 2048)"
  else
    acc_fail "step 4: the 8192 MiB guest's pause keeps ${runs:-no} runs; more than 1024 and at most 2048 were expected"
  fi
  merged=$(acc_log_plain "${node_log}" | grep -F "a memory layer's runs planned" \
    | sed -n "$((planned + 1))p" | grep -oE 'merged_from=[0-9]+' | cut -d= -f2)
  if (( ${merged:-0} >= 3072 && ${merged:-0} > ${runs:-0} )); then
    acc_pass "step 4: the pause merged the ${merged} runs it was handed into ${runs}"
  else
    acc_fail "step 4: the pause was handed ${merged:-no} runs; at least 3072 were expected"
  fi
  succeeds "step 4: it resumes over that layer" tenant_settled resume "${big}"
  after=$(guest "${big}" 'md5sum /mnt/big/file' | awk '{ print $1; exit }')
  if [[ -n ${before} && ${before} == "${after}" ]]; then
    acc_pass "step 4: it reads back its 192 MiB (${after})"
  else
    acc_fail "step 4: it reads back ${after:-nothing}, not ${before:-an expectation}"
  fi
  kill_sandbox "${big}"
}

step_5() {
  acc_note "step 5: restored paged from the publication"
  local before device
  if ! before=$(memory_backings); then
    acc_fail "step 5: the remote process's backings cannot be read"
    return 1
  fi
  restored=$(restore first) || return 1
  acc_pass "step 5: ${first}'s publication runs as ${restored}"
  await_value "step 5: one more memory backing serves the restore" "$((before + 1))" 10 memory_backings
  device=$(jq -r '.block_device // empty' "${data}/memory-backings/${restored}"-*/pager.device.json 2>/dev/null | head -n 1)
  if [[ -z ${device} ]]; then
    acc_fail "step 5: no device record of ${restored}'s memory backing"
  elif device_mapped "${device}"; then
    acc_pass "step 5: a VMM maps the pager's device ${device}, through a node of its own"
  else
    acc_fail "step 5: no VMM maps a node with the number of the pager's device ${device}"
  fi
}

step_6() {
  acc_note "step 6: its remote process dies before the guest reads anything back"
  local pager vmm
  pager=$(pager_pid "${restored}")
  vmm=$(vmm_pid "${restored}")
  if [[ -z ${pager} || -z ${vmm} ]]; then
    acc_fail "step 6: ${restored} has no pager (${pager:-none}) or no VMM (${vmm:-none})"
    return 1
  fi
  kill -KILL "${pager}"
  await_value "step 6: agentrun_remote_up falls to 0 once the remote process is gone" 0 10 \
    node_metric agentrun_remote_up
  sleep 3
  acc_expect "step 6: no guest has ended while its remote process is down" 0 "$(keeper_ends)"
  if kill -0 "${vmm}" 2>/dev/null; then
    acc_pass "step 6: the guest's VMM still runs"
  else
    acc_fail "step 6: the guest's VMM ${vmm} ended"
  fi
  start_remote || return 1
  # The guest blocks on its first missing page until the replacement takes the descriptor back.
  expect_all "step 6: the guest reads back the pattern through the replacement" "${first_sums}" "${restored}"
  await_replacement "${restored}" "${pager}"
  acc_expect "step 6: exactly one backing serves it" 1 "$(sandbox_backings "${restored}")"
  acc_note "step 6: 75 s, for the keeper to judge an idle backing many times and the sweep to pass"
  sleep 75
  expect_all "step 6: 75 s later the guest still reads back the pattern" "${first_sums}" "${restored}"
  # A backing nothing is waiting on is idle, never hung.
  acc_expect "step 6: no keeper judged an idle backing hung" 0 \
    "$(log_count "${node_log}" "a keeper ended a run.* reason=Hung")"
}

step_7() {
  acc_note "step 7: its replacement hangs while the guest writes and verifies memory"
  local pager done stream file deadline
  # The load starts inside the guest, detached, before the pager stops: a hung pager freezes what
  # in the guest touches a missing page, the agent answering a new exec among them.
  succeeds "step 7: a load streaming 192 MiB through free pages starts inside the guest" guest "${restored}" \
    'mkdir -p /mnt/fill && (mountpoint -q /mnt/fill || mount -t tmpfs -o size=224m tmpfs /mnt/fill) && rm -f /root/fill.stream /root/fill.file /root/fill.done && setsid sh -c "sleep 3; yes 0123456789abcdef | head -c 201326592 | tee /mnt/fill/bulk | md5sum > /root/fill.stream; md5sum < /mnt/fill/bulk > /root/fill.file; echo \$? > /root/fill.done" < /dev/null > /dev/null 2>&1 &'
  pager=$(pager_pid "${restored}")
  if [[ -z ${pager} ]]; then
    acc_fail "step 7: no pager serves ${restored}"
    return 1
  fi
  kill -STOP "${pager}"
  stopped_pager="${pager}"
  # Nothing tells the node the pager hung but the beats that stop arriving.
  await_value "step 7: agentrun_remote_up falls to 0 while the remote process hangs" 0 60 \
    node_metric agentrun_remote_up
  acc_expect "step 7: no guest has ended while its remote process hangs" 0 "$(keeper_ends)"
  # The unit's watchdog would kill and restart it; the drill does that itself.
  kill -KILL "${pager}"
  kill -CONT "${pager}" 2>/dev/null
  stopped_pager=""
  start_remote || return 1
  deadline=$((SECONDS + 120))
  done=""
  while (( SECONDS < deadline )); do
    done=$(guest "${restored}" 'cat /root/fill.done 2>/dev/null')
    [[ -n ${done} ]] && break
    sleep 2
  done
  acc_expect "step 7: the load ended within 120 s and its file read back" 0 "${done}"
  stream=$(guest "${restored}" 'cat /root/fill.stream 2>/dev/null' | awk '{ print $1; exit }')
  file=$(guest "${restored}" 'cat /root/fill.file 2>/dev/null' | awk '{ print $1; exit }')
  # The pages it streamed were free at the checkpoint and missing now: the two digests match only
  # if every page the guest blocked on arrived intact.
  if [[ -n ${stream} && ${stream} == "${file}" ]]; then
    acc_pass "step 7: the 192 MiB streamed and read back match (${stream})"
  else
    acc_fail "step 7: the stream read ${stream:-nothing}, the file ${file:-nothing}"
  fi
  acc_expect "step 7: exactly two replacements took back the backings of an earlier process" 2 \
    "$(log_count "${remote_log}" "the backings of an earlier process are taken back reopened=[1-9]")"
}

step_8() {
  acc_note "step 8: online snapshots of the running paged guest, while it gives memory back"
  local i label at_snapshot gaps copy
  at_snapshot=$(sums "${restored}")
  # One loop frees page cache over and over, so the pager's journal grows through every snapshot;
  # the other ticks every 10 ms, so a stop shows as a gap between two lines.
  succeeds "step 8: two loops start in the guest" guest "${restored}" \
    'rm -f /root/ticks; setsid sh -c "while :; do cat /root/cache.bin > /dev/null; echo 1 > /proc/sys/vm/drop_caches; sleep 0.05; done" < /dev/null > /dev/null 2>&1 & echo $! > /root/drop.pid; setsid sh -c "while :; do cat /proc/uptime >> /root/ticks; sleep 0.01; done" < /dev/null > /dev/null 2>&1 & echo $! > /root/tick.pid'
  for i in 1 2 3 4 5; do
    label="online-${i}"
    if (( i == 5 && kill_in_capture )); then
      online_snapshot_killed "${label}" "${restored}" || return 1
    else
      online_snapshot "${label}" "${restored}" || return 1
    fi
    layer_over_base "${label}"
  done
  guest "${restored}" 'kill $(cat /root/drop.pid) $(cat /root/tick.pid) 2>/dev/null; cat /root/ticks' \
    > "${report_dir}/ticks.txt"
  # The longest gap is what a snapshot of a running guest costs the guest.
  gaps=$(awk 'NF { t = $1 + 0; if (n++) { g = t - p; if (g > m) m = g; if (g > 0.05) over++ } p = t }
    END { printf "longest %.2f, gaps over 0.05: %d, ticks: %d", m, over, n }' "${report_dir}/ticks.txt")
  acc_note "step 8: ${gaps}"
  publish online-5 || return 1
  release online-5
  copy=$(restore online-5) || return 1
  expect_all "step 8: the last online snapshot's restore reads back the pattern and cache.bin" \
    "${at_snapshot}" "${copy}"
  kill_sandbox "${copy}"
}

step_9() {
  acc_note "step 9: a paged guest checkpoints, and resumes from the longer chain"
  local before
  rewrite "${restored}"
  before=$(sums "${restored}")
  if (( kill_in_capture )); then
    pause_killed second "${restored}" || return 1
  else
    pause_sealed second "${restored}" || return 1
  fi
  layer_over_base second
  succeeds "step 9: it resumes" tenant_settled resume "${restored}"
  expect_all "step 9: it reads back what it wrote before the pause" "${before}" "${restored}"
  rewrite "${restored}"
  third_sums=$(sums "${restored}")
  pause_sealed third "${restored}" || return 1
  layer_over_base third
  # The parts filled before the third pause; step 11 removes any that appear after.
  find "${data}/memory-parts" -maxdepth 1 -name '*.m.cow' 2>/dev/null | sort > "${report_dir}/parts-at-third.txt"
}

step_10() {
  acc_note "step 10: the longer chain, published and restored"
  local copy
  publish third || return 1
  # The base's generation, the first pause's layer, and one generation for the two layers the
  # pauses over the chain's device wrote, which the publication encodes together.
  acc_expect "step 10: the published chain is three generations deep" 3 "$(chain_depth third)"
  release third
  copy=$(restore third) || return 1
  expect_all "step 10: the longer chain's restore reads back everything" "${third_sums}" "${copy}"
  kill_sandbox "${copy}"
}

# The longer chain's guest mapped its part through a device, which makes the part due for a
# fill, and a pass can fill it in the second before the guest is killed: the restore that follows
# would then find a filled copy instead of the device it is meant to test.
drop_parts_filled_since_third() {
  local part
  for part in "${data}"/memory-parts/*.m.cow; do
    [[ -e ${part} ]] || continue
    if ! grep -qxF "${part}" "${report_dir}/parts-at-third.txt" 2>/dev/null; then
      rm -f "${part:?}"
      acc_note "step 11: removed ${part##*/}, a part filled since the third pause"
    fi
  done
}

step_11() {
  acc_note "step 11: the node is restarted and keeps the empty base as its chains' base"
  local image links
  restart_node drop_parts_filled_since_third
  await_value "step 11: exactly one held image" 1 180 held_count || return 1
  acc_expect "step 11: no checkpoint's chain was decoded whole" 0 \
    "$(log_count "${node_log}" "a flat memory image is built")"
  image=$(held_images | head -n 1)
  # Every chain here is the empty generation and the layers encoded as one over it: the image
  # they share is the empty base, which no build decodes.
  acc_expect "step 11: the image is the empty base: it allocates nothing" 0 \
    "$(stat -c %b "${image}" 2>/dev/null)"
  acc_expect "step 11: the image holds the guest's whole memory" "$((template_mib * 1024 * 1024))" \
    "$(stat -c %s "${image}" 2>/dev/null)"
  links=$(stat -c %h "${image}" 2>/dev/null)
  if (( ${links:-0} >= 2 )); then
    acc_pass "step 11: the image is one inode with the bases of the checkpoints over it (${links} links)"
  else
    acc_fail "step 11: the image has ${links:-no} links; one inode with the bases of the checkpoints over it was expected"
  fi
}

step_12() {
  acc_note "step 12: a restore maps the image as its base and a device of the generations over it"
  local parts copy image inode pager
  await_value "step 12: the leases of ended guests have ended" 0 20 leases
  parts=$(log_count "${node_log}" "a filled memory part is built")
  copy=$(restore third) || return 1
  await_value "step 12: the restore holds one lease" 1 20 leases
  acc_expect "step 12: one memory backing: a device of the generations over the image" 1 \
    "$(sandbox_backings "${copy}")"
  expect_restore_map "step 12: the restore maps the image as its base and a device of the generations over it" \
    "${copy}" image+part-device
  expect_all "step 12: it reads back everything" "${third_sums}" "${copy}"
  await_count_above "step 12: a maintenance pass fills the part behind it" "${node_log}" \
    "a filled memory part is built" "${parts}" 120
  image=$(held_images | head -n 1)
  inode=$(stat -c %i "${image}" 2>/dev/null)
  pager=$(pager_pid "${copy}")
  restart_node
  expect_all "step 12: under a restarted daemon it reads on through its own device" "${third_sums}" "${copy}"
  if [[ -n ${pager} ]] && [[ $(pager_pid "${copy}") == "${pager}" ]] && kill -0 "${pager}" 2>/dev/null; then
    acc_pass "step 12: its backing still serves it (${pager})"
  else
    acc_fail "step 12: its backing does not serve it any more (was ${pager:-none}, now $(pager_pid "${copy}"))"
  fi
  if [[ -n ${inode} && -f ${image} && $(stat -c %i "${image}") == "${inode}" ]]; then
    acc_pass "step 12: the image survives the daemon's restart"
  else
    acc_fail "step 12: the image ${image:-none} did not survive the daemon's restart"
  fi
  kill_sandbox "${copy}"
}

step_13() {
  acc_note "step 13: the next restore maps the image and the part's filled copy, with no device"
  await_value "step 13: the killed guest's lease ends" 0 20 leases
  await_value "step 13: no memory backing is left" 0 30 memory_backings
  restored5=$(restore third) || return 1
  acc_expect "step 13: no memory backing serves the restore" 0 "$(memory_backings)"
  await_value "step 13: the restore holds one lease" 1 20 leases
  expect_restore_map "step 13: the restore maps the image and the part's filled copy" "${restored5}" image+part
  expect_all "step 13: it reads back everything" "${third_sums}" "${restored5}"
  rewrite "${restored5}"
  rewrite "${restored5}"
  fourth_sums=$(sums "${restored5}")
}

step_14() {
  acc_note "step 14: it checkpoints as layers over the image"
  local dir="" depth parts copy name="" descriptor="" chain hex decoded resumed
  pause_sealed fourth "${restored5}" || return 1
  if dir=$(checkpoint_dir fourth) && [[ ! -e ${dir}/${own_memory_file} ]] && layered_form "${dir}"; then
    acc_pass "step 14: the checkpoint has no memory file of its own and is a layer"
  else
    acc_fail "step 14: the checkpoint is not a layer over the image (${dir:-no directory})"
  fi
  # A pause answers once its VMM has the kill signal; the lease goes with the launch, when the
  # VMM has exited.
  await_value "step 14: the paused guest's lease ends shortly after the pause answered" 0 20 leases
  depth=$(chain_depth third)
  publish fourth || return 1
  acc_expect "step 14: the chain gained exactly one generation over the third pause's" \
    "$((depth + 1))" "$(chain_depth fourth)"
  release fourth
  parts=$(log_count "${node_log}" "a filled memory part is built")
  copy=$(restore fourth) || return 1
  await_value "step 14: the restore holds one lease on the image" 1 20 leases
  acc_expect "step 14: a device of the generations serves it over the image" 1 "$(sandbox_backings "${copy}")"
  expect_restore_map "step 14: it maps the image and a part device" "${copy}" image+part-device
  expect_all "step 14: it reads back everything" "${fourth_sums}" "${copy}"
  await_count_above "step 14: the part is filled behind it" "${node_log}" \
    "a filled memory part is built" "${parts}" 120
  rewrite "${copy}"
  fifth_sums=$(sums "${copy}")
  pause_sealed fifth "${copy}" || return 1
  if dir=$(checkpoint_dir fifth); then
    name=$(basename "${dir}")
    # The node removes staging directories while the walk runs; the walk's own status is ignored.
    descriptor=$(find "${data}" -path "*/holds/${name}/part.*.m.cow" -print -quit 2>/dev/null)
  fi
  if [[ -n ${descriptor} ]]; then
    acc_pass "step 14: its hold keeps the part's descriptor below its own layer (${descriptor##*/})"
  else
    acc_fail "step 14: the hold ${name:-of the fifth pause} keeps no part's descriptor"
  fi
  succeeds "step 14: it resumes" tenant_settled resume "${copy}"
  resumed="${copy}"
  expect_all "step 14: it reads back what it wrote over the part" "${fifth_sums}" "${resumed}"
  await_value "step 14: the filled copy maps in the part's place: no device serves it" 0 30 \
    sandbox_backings "${resumed}"
  # A resume stands on its own checkpoint: its layer and the part's filled copy over the base the
  # checkpoint links, under no lease of the catalog's.
  expect_restore_map "step 14: it maps its own layers over the part's filled copy, with no device" \
    "${resumed}" layers
  # One more restore, after deleting the whole-chain image the node decoded meanwhile.
  chain=$(jq -r '.memory_chain.document_digest // empty' "${ops}/fourth.published.json")
  hex="${chain#sha256:}"
  decoded=$(acc_log_plain "${node_log}" | grep -F "a flat memory image is built" \
    | grep -E "chain=(sha256:)?${hex} " | grep -oE 'image=[^ ]+' | tail -n 1 | cut -d= -f2)
  if [[ -n ${decoded} && -d ${data}/flat-memory/${decoded} ]]; then
    rm -rf "${data:?}/flat-memory/${decoded:?}"
    acc_note "step 14: deleted the whole-chain image ${decoded} the node decoded meanwhile"
  else
    acc_note "step 14: the node decoded no whole-chain image of ${chain} to delete"
  fi
  copy=$(restore fourth) || return 1
  acc_expect "step 14: the next restore maps the image and the filled copy: no device serves it" 0 \
    "$(sandbox_backings "${copy}")"
  expect_restore_map "step 14: it maps the image and the filled copy" "${copy}" image+part
  expect_all "step 14: it reads back everything" "${fourth_sums}" "${copy}"
  extra_guests=("${resumed}" "${copy}")
}

step_15() {
  acc_note "step 15: an image that is gone is a miss, and the restore pages"
  local part parts copy
  kill_sandbox "${extra_guests[0]:-}"
  kill_sandbox "${extra_guests[1]:-}"
  await_value "step 15: the killed guests' leases end" 0 20 leases
  lose_images "step 15"
  # The filled copies go too: with them the restore would lay the checkpoint's data over the
  # empty base it makes again, and nothing would page.
  for part in "${data}"/memory-parts/*.m.cow; do
    [[ -e ${part} ]] || continue
    rm -f "${part:?}"
    acc_note "step 15: deleted the filled part ${part##*/}"
  done
  parts=$(log_count "${node_log}" "a filled memory part is built")
  copy=$(restore fourth) || return 1
  # The lost image was the empty base, which the restore makes again as it plans: holes cost
  # nothing to make, and only the checkpoint's data is paged.
  await_value "step 15: the restore holds one lease, on the empty base made again" 1 20 leases
  # The killed guests' root backings may still be going: the count is what they leave.
  await_value "step 15: one memory backing pages its data" 1 20 memory_backings
  expect_restore_map "step 15: it maps the image made again and a part device" "${copy}" image+part-device
  expect_all "step 15: it reads back everything through the device" "${fourth_sums}" "${copy}"
  await_value "step 15: the node holds one image again" 1 120 held_count
  # The restores of step 16 map the filled copy, with no device.
  await_count_above "step 15: the part is filled again behind it" "${node_log}" \
    "a filled memory part is built" "${parts}" 120
  extra_guests=("${copy}")
}

step_16() {
  acc_note "step 16: several restores of one checkpoint share one image"
  local i id ids=() rss=0 pss=0 pid resident proportional
  kill_sandbox "${extra_guests[0]:-}"
  await_value "step 16: no memory backing is left" 0 30 memory_backings
  await_value "step 16: no lease is left" 0 20 leases
  # Each restore by its own pid: a bare wait would also wait for the node's processes.
  local -a restores=()
  for i in 1 2 3 4; do
    (restore_raw fourth '["served", "assembled"]' > "${ops}/parallel-${i}.id") &
    restores+=("$!")
  done
  wait "${restores[@]}"
  for i in 1 2 3 4; do
    id=$(head -n 1 "${ops}/parallel-${i}.id" 2>/dev/null)
    [[ -n ${id} ]] && ids+=("${id}")
  done
  acc_expect "step 16: all four parallel restores are admitted" 4 "${#ids[@]}"
  acc_expect "step 16: four leases" 4 "$(leases)"
  acc_expect "step 16: still one image" 1 "$(held_count)"
  acc_expect "step 16: no backing serves any of them" 0 "$(memory_backings)"
  for id in "${ids[@]}"; do
    expect_all "step 16: ${id} reads back everything" "${fourth_sums}" "${id}"
  done
  # The gap between resident and proportional memory is what the guests share.
  for pid in $(vmm_pids); do
    read -r resident proportional < <(awk '/^Rss:/ { r = $2 } /^Pss:/ { p = $2 } END { print r + 0, p + 0 }' \
      "/proc/${pid}/smaps_rollup" 2>/dev/null)
    rss=$((rss + ${resident:-0}))
    pss=$((pss + ${proportional:-0}))
  done
  acc_note "step 16: every VMM together: resident $((rss / 1024)) MiB, proportional $((pss / 1024)) MiB"
  for id in "${ids[@]}"; do kill_sandbox "${id}"; done
  await_value "step 16: every lease ends with its guest" 0 20 leases
  acc_expect "step 16: the image outlives its guests" 1 "$(held_count)"
}

step_17() {
  acc_note "step 17: a restore with the remote process down and the origin gone"
  local copy="" refused
  mv "${origin}" "${origin}.away"
  acc_stop_checked node-remote
  await_value "step 17: agentrun_remote_up falls to 0" 0 30 node_metric agentrun_remote_up
  if copy=$(restore_raw fourth '["assembled"]'); then
    acc_pass "step 17: a restore that may assemble its disk runs as ${copy}"
    await_value "step 17: it holds one lease" 1 20 leases
    expect_all "step 17: it reads back everything from the image" "${fourth_sums}" "${copy}"
  else
    acc_fail "step 17: a restore that may assemble its disk was refused: $(tail -n 1 "${cli_log}" | head -c 400)"
    copy=""
  fi
  # A disk that only the remote process can serve keeps its explicit dependency.
  if refused=$(restore_raw fourth '["served"]'); then
    acc_fail "step 17: a restore that allows only a served disk ran as ${refused}"
    kill_sandbox "${refused}"
  else
    acc_pass "step 17: a restore that allows only a served disk is refused"
  fi
  mv "${origin}.away" "${origin}"
  start_remote || return 1
  await_value "step 17: agentrun_remote_up is 1 again" 1 30 node_metric agentrun_remote_up
  extra_guests=("${copy}")
  [[ -n ${copy} ]]
}

step_18() {
  acc_note "step 18: disk pressure"
  local guest_id="${extra_guests[0]:-}" image inode evicted deadline installed copy
  image=$(held_images | head -n 1)
  inode=$(stat -c %i "${image}" 2>/dev/null)
  evicted=$(node_metric_sum agentrun_disk_evicted_bytes_total)
  fill_to 0.88
  # The sweep that finds the disk above the watermark evicts what the node can fetch again and
  # reports the level it leaves, which may be below the watermark again: either says it was above.
  deadline=$((SECONDS + 90))
  until pressured "${evicted}"; do
    (( SECONDS < deadline )) || break
    sleep 2
  done
  if pressured "${evicted}"; then
    acc_pass "step 18: the node sees the disk above its eviction watermark"
  else
    acc_fail "step 18: the node never saw the disk above its eviction watermark"
  fi
  sleep 25
  if [[ -n ${inode} && -f ${image} && $(stat -c %i "${image}") == "${inode}" ]] \
    && held_images | grep -qxF "${image}"; then
    acc_pass "step 18: the exact image the guest maps is not evicted and is still held"
  else
    acc_fail "step 18: the image the guest maps (${image:-none}) was evicted or is no longer held"
  fi
  expect_all "step 18: its guest reads on" "${fourth_sums}" "${guest_id}"
  kill_sandbox "${guest_id}"
  await_value "step 18: the guest's lease ends" 0 20 leases
  fill_to 0.88
  sleep 25
  # It allocates nothing: evicting it would free no byte and cost the next restore a new one.
  if [[ -f ${image} ]] && held_images | grep -qxF "${image}"; then
    acc_pass "step 18: with the guest gone, the idle image stays"
  else
    acc_fail "step 18: with the guest gone, the image was evicted"
  fi
  fill_to 0.88
  installed=$(node_metric agentrun_flat_memory_installed_total)
  copy=$(restore fourth) || { fill_to 0; return 1; }
  expect_all "step 18: above the watermark, a restore still reads back everything" "${fourth_sums}" "${copy}"
  sleep 40
  acc_expect "step 18: above the watermark, no flat memory image is installed" "${installed}" \
    "$(node_metric agentrun_flat_memory_installed_total)"
  kill_sandbox "${copy}"
  fill_to 0
}

run_steps() {
  step_1 || acc_die "step 1 published no checkpoint, which the later steps restore"
  step_2
  step_3
  step_4
  step_5
  [[ -n ${restored} ]] || acc_die "step 5 restored no guest, which steps 6 to 10 read"
  step_6
  step_7
  step_8
  step_9
  step_10
  if (( layered )); then
    step_11
    step_12
    step_13
    [[ -n ${restored5} ]] || acc_die "step 13 restored no guest, which steps 14 to 18 read"
    step_14
    step_15
    step_16
    step_17
    step_18
  fi
  completed=1
}

# ---------------------------------------------------------------------------------------------
# Setup.

# Guests are restored over memory backings: the socket check allows for their listeners.
export ACC_PAGED=1
acc_require_socket_fit "${mount_dir}"
acc_scratch_create "${image}" "${mount_dir}" "${size}"
trap teardown EXIT

mkdir -p "${data}" "${artifacts}" "${secrets}" "${config_dir}" "${config_dir}/egress-policies" \
  "${origin}" "${run_dir}" "${ops}"
chmod 0700 "${secrets}"

# This run's node has no configuration yet, and the runtime profile's names another deployment.
if ! env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR="${data}" AGENTRUN_ARTIFACT_ROOT="${artifacts}" \
  scripts/doctor.sh > "${report_dir}/doctor.log" 2>&1; then
  acc_die "scripts/doctor.sh failed: $(grep FAIL "${report_dir}/doctor.log" | tr '\n' ' ')"
fi

cp --reflink=auto "${rootfs}" "${mount_dir}/rootfs.ext4" && chmod 0444 "${mount_dir}/rootfs.ext4" \
  || acc_die "the template image cannot be copied onto the scratch"
acc_stage_tools "${tools}" "${mount_dir}"
tools="${ACC_TOOLS}"
for name in admin-token control-token tenant-token ingress-forwarding-key; do
  acc_secret "${secrets}/${name}"
done
cp deploy/deny.always.example "${config_dir}/deny.always"
: > "${config_dir}/internal-allow.list"
(( kill_in_capture )) && build_shim

write_node_file
acc_toml_valid "${node_toml}" || acc_die "the node file does not parse"
"${bin}/agentrund" --config "${node_toml}" --check > "${report_dir}/check.log" 2>&1 \
  || acc_die "agentrund refuses the configuration: $(tail -n 2 "${report_dir}/check.log")"

acc_start_remote node "${remote_log}" "${bin}/agentrund" "${node_toml}"
acc_wait_remote "${run_dir}" node-remote 120 \
  || acc_die "the remote process does not serve: $(tail -n 3 "${remote_log}")"
acc_start_net node "${report_dir}/net.log" "${bin}/agentrund" "${node_toml}"
acc_wait_net "${run_dir}" node-net 60 \
  || acc_die "the network process does not serve: $(tail -n 3 "${report_dir}/net.log")"
start_node
# A node decodes a template's disk some time after it starts, and a start before that is served
# from the chain; restores with no remote process need the local disk.
acc_wait_overlay_decoded "${node_log}" \
  || acc_die "the node did not decode the template's disk: $(tail -n 3 "${node_log}")"

acc_alone "at start" || acc_note "other nodes share this host: the gaps and memory figures are only indicative"
run_steps
acc_alone "at end" || acc_note "other nodes shared this host by the end of the run"
exit
