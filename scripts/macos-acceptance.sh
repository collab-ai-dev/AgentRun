#!/usr/bin/env bash
# A macOS guest on one standalone Cloud Hypervisor node, from a disk that the caller prepared: this
# script makes no image and pulls nothing. Whoever runs it answers for Apple's terms.
#
#   disk       the encoder takes the raw disk under its runtime, and the node starts on that runtime
#   refusals   a create of another shape and a pause without the memory are refused
#   boot       a cold create answers with its agent bound: the guest writes to its APFS volume, a
#              user is logged in, and what the image was prepared with still holds: no screen saver,
#              no network time, no performance counters. With --egress-host it reaches that host
#   desktop    the screen is a PNG, a tap changes it, a point outside is refused, the elements of the
#              application in front are read, and the text that is typed into it is there
#   life       after a pause of --paused-secs and a resume the clock is right and the guest's own
#              time has left the pause out; a fork is whole; a new control process has both
#   startup    a startup snapshot is taken, and each of --creates sandboxes from it is whole; the
#              time of each one is in the report, and no average
#   rest       a sandbox from the snapshot that nobody touches rests within --rest-secs
#   lock       once its session is locked, a read of the elements says so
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
usage: scripts/macos-acceptance.sh --image FILE --mount DIR --disk RAW --runtime JSON
         --firmware FILE --agent-disk IMAGE [--cloud-hypervisor BINARY] [--kernel KERNEL]
         [--probe-v4 HOST:PORT] [--probe-v6 [ADDR]:PORT] [--dns-resolver ADDR:PORT]
         [--egress-host HOST] [--creates N] [--paused-secs S] [--rest-secs S] [--size SIZE]
         [--port-base PORT] [--report-dir DIR] [--no-build]

  --image FILE         scratch filesystem image to create; must not exist
  --mount DIR          where it is mounted; absent or empty, at most 46 bytes
  --disk RAW           the prepared macOS disk, raw
  --runtime JSON       its runtime, as `agentrun-remote-image encode-disk` takes it
  --firmware FILE      the firmware that the runtime names; read only to everyone
  --agent-disk IMAGE   the macOS agent disk of scripts/guest/build-agent-disk.sh
  --egress-host HOST   a host that answers HTTPS on port 443 (none: no egress step)
  --creates N          sandboxes made from the startup snapshot, one after the other (12)
  --paused-secs S      how long the sandbox stays paused (40)
  --rest-secs S        how long a sandbox may take until it rests (300)
  --size SIZE          scratch filesystem size (200G)
  --port-base PORT     node API; +1 the node ingress; +2 checked free (2760 + 1000 x slot)
USAGE
  exit 2
}

image=
mount_dir=
disk=
runtime=
firmware=
agent_disk=
cloud_hv="${AGENTRUN_CLOUD_HYPERVISOR:-}"
kernel="${AGENTRUN_CLOUD_HYPERVISOR_KERNEL:-}"
probe_v4="${AGENTRUN_PROBE_V4:-}"
probe_v6="${AGENTRUN_PROBE_V6:-}"
dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
egress_host=
creates=12
paused_secs=40
rest_secs=300
size=200G
port_base=
report_dir=
no_build=0

while (($#)); do
  case "$1" in
    --image) image="${2:-}"; shift 2 || usage ;;
    --mount) mount_dir="${2:-}"; shift 2 || usage ;;
    --disk) disk="${2:-}"; shift 2 || usage ;;
    --runtime) runtime="${2:-}"; shift 2 || usage ;;
    --firmware) firmware="${2:-}"; shift 2 || usage ;;
    --agent-disk) agent_disk="${2:-}"; shift 2 || usage ;;
    --cloud-hypervisor) cloud_hv="${2:-}"; shift 2 || usage ;;
    --kernel) kernel="${2:-}"; shift 2 || usage ;;
    --probe-v4) probe_v4="${2:-}"; shift 2 || usage ;;
    --probe-v6) probe_v6="${2:-}"; shift 2 || usage ;;
    --dns-resolver) dns_resolver="${2:-}"; shift 2 || usage ;;
    --egress-host) egress_host="${2:-}"; shift 2 || usage ;;
    --creates) creates="${2:-}"; shift 2 || usage ;;
    --paused-secs) paused_secs="${2:-}"; shift 2 || usage ;;
    --rest-secs) rest_secs="${2:-}"; shift 2 || usage ;;
    --size) size="${2:-}"; shift 2 || usage ;;
    --port-base) port_base="${2:-}"; shift 2 || usage ;;
    --report-dir) report_dir="${2:-}"; shift 2 || usage ;;
    --no-build) no_build=1; shift ;;
    *) usage ;;
  esac
done

acc_slot_claim 1
[[ -n "${port_base}" ]] || port_base=$(acc_slot_port 2760)
for value in "${image}" "${mount_dir}" "${disk}" "${runtime}" "${firmware}" "${agent_disk}" "${cloud_hv}" \
  "${kernel}" "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  [[ -n "${value}" ]] || usage
done
[[ "${port_base}" =~ ^[0-9]+$ ]] && (( port_base > 0 && port_base + 2 < 65536 )) || usage
[[ "${creates}" =~ ^[1-9][0-9]*$ && "${paused_secs}" =~ ^[1-9][0-9]*$ && "${rest_secs}" =~ ^[1-9][0-9]*$ ]] || usage
[[ -z "${egress_host}" || "${egress_host}" =~ ^[A-Za-z0-9.-]+$ ]] || usage
acc_args_checked

[[ -n "${report_dir}" ]] || report_dir=$(mktemp -d /tmp/macos-acceptance.XXXXXX)
acc_report_init "${report_dir}"
node_port=${port_base}
ingress_port=$((port_base + 1))
endpoint="http://127.0.0.1:${node_port}"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"
config="${mount_dir}/config"
secrets="${mount_dir}/secrets"
node_toml="${config}/node.toml"

acc_require_host curl openssl python3 fuser ss mount cmp
acc_require_cloud_hypervisor "${cloud_hv}" "${kernel}"
cloud_hv="${ACC_CLOUD_HYPERVISOR}"
acc_require_file "--disk" "${disk}"
acc_require_file "--runtime" "${runtime}"
acc_require_file "--firmware" "${firmware}"
acc_require_file "--agent-disk" "${agent_disk}"
[[ "$(acc_json "${runtime}" platform os)" == macos ]] || acc_die "${runtime} is no macOS runtime"
vcpus=$(acc_json "${runtime}" boot vm_shape vcpus)
mem_mib=$(acc_json "${runtime}" boot vm_shape memory_mib)
[[ "${vcpus}" =~ ^[0-9]+$ && "${mem_mib}" =~ ^[0-9]+$ ]] || acc_die "${runtime} names no shape"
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
  acc_kill_on_scratch "${cloud_hv}"
  acc_close_backings "${mount_dir}/run"
  acc_stop_checked node-remote
  acc_stop_checked node-net
  [[ -d "${config}" ]] && cp -r "${config}" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${cloud_hv}"
  acc_cgroup_tree_destroy "${report_dir}/node.log"
  acc_native_net_destroy "${report_dir}/node.log"
  acc_result "macos acceptance" "${report_dir}"
  exit $?
}

acc_scratch_create "${image}" "${mount_dir}" "${size}"
trap teardown EXIT
mkdir -p "${mount_dir}/node" "${mount_dir}/artifacts" "${secrets}" "${config}" "${mount_dir}/origin" \
  "${mount_dir}/work"
chmod 0700 "${secrets}"
work="${mount_dir}/work"
for secret in admin-token control-token tenant-token ingress-forwarding-key; do
  acc_secret "${secrets}/${secret}"
done
cp deploy/deny.always.example "${config}/deny.always"
: > "${config}/internal-allow.list"

# --- helpers ------------------------------------------------------------------------------------

# A cold create waits for the whole of macOS's boot, which the node bounds at 600 seconds.
cli() {
  "${bin}/agentrun" --endpoint "${endpoint}" --token-file "${secrets}/tenant-token" \
    --request-timeout-secs 720 --attempts 1 "$@"
}
tenant() { cli sandbox "$@"; }
admin() { # <method> <path> <JSON body>
  curl -sS --fail-with-body --max-time 1200 -X "$1" -H "content-type: application/json" \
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
# A command line of the guest's shell, as root.
mac() { # <sandbox> <command line>
  tenant exec "$1" -- /bin/sh -c "$2" 2>> "${report_dir}/cli.log"
}
# One line as the user on the screen, whose settings and whose applications these are.
as_user() { # <sandbox> <command line without a single quote>
  mac "$1" "user=\$(stat -f %Su /dev/console); launchctl asuser \$(id -u \$user) sudo -u \$user /bin/sh -c '$2'"
}
last_line() { tail -n 1 | tr -d '\r'; }
elements() { # <sandbox> <request>
  printf '%s\n' "$2" > "${work}/elements.json"
  cli desktop accessibility "$1" --request "${work}/elements.json"
}
pointer() { # <sandbox> <request>
  printf '%s\n' "$2" > "${work}/pointer.json"
  cli desktop pointer "$1" --actions "${work}/pointer.json"
}
screen() { # <sandbox> <file>
  rm -f "$2"
  cli desktop screen "$1" --output "$2" 2>> "${report_dir}/cli.log"
}

# What a guest shows after each step of its life. The clock is judged against this host's: the
# reading takes a while, so the two moments around it bound the guest's.
mac_is_whole() { # <sandbox> <when>
  local id="$1" when="$2" before now after shot="${work}/whole.png" kept
  acc_expect "the guest writes to its own volume ${when}" "written" \
    "$(mac "${id}" 'f=/System/Volumes/Data/private/var/tmp/acceptance; echo written > $f && cat $f' | last_line)"
  before=$(printf '%(%s)T' -1)
  now=$(mac "${id}" 'date +%s' | last_line)
  after=$(printf '%(%s)T' -1)
  if [[ "${now}" =~ ^[0-9]+$ ]] && (( now >= before - 1 && now <= after + 1 )); then
    acc_pass "the guest's clock is this host's ${when}"
  else
    acc_fail "the guest's clock says ${now:-nothing} ${when}, and this host's ${before} to ${after}"
  fi
  if screen "${id}" "${shot}" && [[ "$(head -c 4 "${shot}" | tail -c 3)" == PNG ]]; then
    acc_pass "a picture is taken ${when} ($(stat -c %s "${shot}") bytes)"
  else
    acc_fail "no picture ${when}"
  fi
  if [[ -n "${egress_host}" ]]; then
    acc_expect "the guest gets an answer from https://${egress_host}/ ${when}" 0 \
      "$(mac "${id}" "curl -sS -o /dev/null --max-time 20 https://${egress_host}/; echo \$?" | last_line)"
  fi
  kept="${report_dir}/macos-${id}.log"
  mac "${id}" 'log show --style compact --last 2m --predicate "messageType >= 16" | tail -n 200' >> "${kept}"
}

# The guest's own time in microseconds, which stands still while no VMM runs it.
own_time() { mac "$1" 'sysctl -n kern.monotonicclock_usecs' | last_line | cut -d' ' -f1; }

vmm_of() { # <sandbox>: the process that the driver's owner manifest names
  local file
  for file in "${mount_dir}"/node/vms/*/owner.json; do
    [[ -f "${file}" ]] || continue
    [[ "$(acc_json "${file}" owner_lease sandbox_id 2>/dev/null)" == "$1" ]] || continue
    acc_json "${file}" pid
    return 0
  done
  return 1
}

start_control() {
  acc_start_node node "${report_dir}/node.log" env RUST_LOG=agentrun=info,warn "${bin}/agentrund" --config "${node_toml}"
  acc_wait_port "${node_port}" node 240 && acc_wait_ready "${node_port}" node 240
}

# --- the disk and the node ------------------------------------------------------------------------

"${bin}/agentrun-remote-image" encode-disk --image "${disk}" --out "${mount_dir}/objects" --runtime "${runtime}" \
  --tenant accept01 > "${report_dir}/encode.json" 2> "${report_dir}/encode.log" \
  || acc_die "the disk was not encoded: $(tail -n 2 "${report_dir}/encode.log" | tr '\n' ' ')"
manifest="${mount_dir}/objects/$(acc_json "${report_dir}/encode.json" manifest_digest)"
acc_require_file "the encoder's manifest" "${manifest}"
acc_pass "the disk is encoded under its runtime"
cp "${agent_disk}" "${mount_dir}/agent-disk.img" && chmod 0444 "${mount_dir}/agent-disk.img" \
  || acc_die "cannot copy ${agent_disk} onto the scratch"

cp deploy/agentrund.example.toml "${node_toml}"
acc_node_dirs "${node_toml}" "${mount_dir}/node"
acc_toml_set "${node_toml}" node run_dir "\"${mount_dir}/run\""
acc_toml_set "${node_toml}" api listen "\"127.0.0.1:${node_port}\""
acc_toml_set "${node_toml}" api transport '"loopback-cleartext"'
acc_toml_set "${node_toml}" api advertise "\"127.0.0.1:${node_port}\""
acc_toml_drop "${node_toml}" tls
acc_toml_set "${node_toml}" vmm backend '"cloud-hv"'
acc_toml_drop "${node_toml}" vmm.firecracker
acc_toml_set "${node_toml}" vmm tools_drive "\"${mount_dir}/agent-disk.img\""
acc_toml_set "${node_toml}" machine default_vcpus "${vcpus}"
acc_toml_set "${node_toml}" machine default_mem_mib "${mem_mib}"
acc_toml_set "${node_toml}" pool.process low_watermark 0
acc_toml_set "${node_toml}" pool.process high_watermark 0
acc_toml_set "${node_toml}" artifact_storage root "\"${mount_dir}/artifacts\""
acc_toml_set "${node_toml}" artifact_storage.origin root "\"${mount_dir}/origin\""
acc_toml_drop "${node_toml}" template.artifacts
acc_toml_set "${node_toml}" network deny_always_file "\"${config}/deny.always\""
acc_toml_set "${node_toml}" network internal_allow_file "\"${config}/internal-allow.list\""
acc_toml_set "${node_toml}" network.audit file "\"${mount_dir}/run/net/egress-audit.jsonl\""
acc_toml_set "${node_toml}" network.ingress listen "\"127.0.0.1:${ingress_port}\""
acc_toml_set "${node_toml}" network.ingress advertise "\"127.0.0.1:${ingress_port}\""
acc_toml_set "${node_toml}" network.ingress transport '"loopback-cleartext"'
acc_toml_set "${node_toml}" network.ingress forwarded_metadata_key_file "\"${secrets}/ingress-forwarding-key\""
acc_toml_drop "${node_toml}" network.ingress.tls
acc_toml_set "${node_toml}" network.native dns_resolver "\"${dns_resolver}\""
acc_native_plane "${node_toml}"
acc_slot_node "${node_toml}" node1
acc_toml_set "${node_toml}" network.probes ipv4_endpoint "\"${probe_v4}\""
acc_toml_set "${node_toml}" network.probes ipv6_endpoint "\"${probe_v6}\""
acc_toml_set "${node_toml}" auth admin_token_file "\"${secrets}/admin-token\""
acc_toml_set "${node_toml}" auth control_token_file "\"${secrets}/control-token\""
acc_ticket_keys "${node_toml}" "${secrets}"
acc_toml_drop "${node_toml}" auth.tenants
acc_toml_drop "${node_toml}" capacity.disk.volumes
acc_toml_set "${node_toml}" capacity.disk node_reserve_mib 0
acc_toml_set "${node_toml}" hydration dirs "[\"${mount_dir}/node/hydrated\"]"
acc_toml_set "${node_toml}" remote_block sparse_cache_dir "\"${mount_dir}/node/sparse-chunks\""
acc_toml_set "${node_toml}" remote_block.range_provider enabled false
acc_toml_drop "${node_toml}" mounts
{
  printf '\n[vmm.cloud_hv]\nbinary = "%s"\nfirmware = "%s"\n' "${cloud_hv}" "$(readlink -f "${firmware}")"
  # The runtime's own document, table by table: the node boots no other one.
  python3 -I - "${runtime}" <<'PY'
import json
import sys


def table(name, fields):
    print(f"\n[{name}]")
    for key, value in fields.items():
        if not isinstance(value, dict):
            print(f"{key} = {json.dumps(value)}")
    for key, value in fields.items():
        if isinstance(value, dict):
            table(f"{name}.{key}", value)


with open(sys.argv[1], encoding="utf-8") as handle:
    for key, value in json.load(handle).items():
        table(f"vmm.cloud_hv.runtime.{key}", value)
PY
  cat <<TOML

[[auth.tenants]]
name = "accept01"
token_file = "${secrets}/tenant-token"

[template.artifacts.macos]
backend = "cloud-hv"
mounts = []

[template.artifacts.macos.remote_rootfs]
manifest_path = "${manifest}"
TOML
} >> "${node_toml}"
acc_toml_valid "${node_toml}" || acc_die "the node file does not parse"
"${bin}/agentrund" --config "${node_toml}" --check > "${report_dir}/check.log" 2>&1 \
  || acc_die "agentrund refuses the configuration: $(tail -n 2 "${report_dir}/check.log" | tr '\n' ' ')"

acc_start_remote node "${report_dir}/remote.log" "${bin}/agentrund" "${node_toml}"
acc_wait_remote "${mount_dir}/run" node-remote 120 \
  || acc_die "the remote process did not serve: $(tail -n 3 "${report_dir}/remote.log" | tr '\n' ' ')"
acc_start_net node "${report_dir}/net.log" "${bin}/agentrund" "${node_toml}"
acc_wait_net "${mount_dir}/run" node-net 60 \
  || acc_die "the network process did not bind: $(tail -n 3 "${report_dir}/net.log" | tr '\n' ' ')"
start_control || acc_die "the node did not become ready: $(tail -n 3 "${report_dir}/node.log" | tr '\n' ' ')"
acc_wait_templates "${report_dir}/node.log" || acc_die "the node does not hold the template of its file"

# --- a cold guest -----------------------------------------------------------------------------------

shape=(--vcpus "${vcpus}" --mem-mib "${mem_mib}")
refused "a create of another shape is refused" "shape" \
  tenant create --template macos --vcpus "$((vcpus + 1))" --mem-mib "${mem_mib}"

started=$(acc_now_ms)
id=$(tenant create --template macos "${shape[@]}" -o json 2>> "${report_dir}/cli.log" \
  | tee "${report_dir}/create.json" | sandbox_ids | head -n 1)
[[ -n "${id}" ]] || acc_die "macOS did not boot: $(tail -n 1 "${report_dir}/cli.log")"
acc_pass "${id} booted and was ready in $(($(acc_now_ms) - started)) ms (one reading)"
acc_note "macOS $(mac "${id}" 'sw_vers -productVersion' | last_line)"
mac_is_whole "${id}" "after its boot"
user=$(mac "${id}" 'for i in $(seq 60); do u=$(stat -f %Su /dev/console); [ "$u" = root ] || break; sleep 1; done; echo $u' | last_line)
if [[ -n "${user}" && "${user}" != root ]]; then
  acc_pass "a user is logged in at the screen (${user})"
else
  acc_fail "nobody is logged in at the screen a minute after the boot"
fi
acc_expect "the guest sees no performance counters" 0 "$(mac "${id}" 'sysctl -n kern.monotonic.supported' | last_line)"
acc_expect "no screen saver starts" 0 \
  "$(as_user "${id}" 'defaults -currentHost read com.apple.screensaver idleTime' | last_line)"
acc_expect "the guest asks no time server" "Network Time: Off" \
  "$(mac "${id}" 'systemsetup -getusingnetworktime' | last_line)"
refused "a pause without the memory is refused" "does not support disk snapshots" \
  tenant pause "${id}" --kind filesystem-only

# --- its desktop -------------------------------------------------------------------------------------

mac "${id}" 'sleep 5' > /dev/null
as_user "${id}" 'open -a TextEdit; sleep 3; osascript -e "tell application \"TextEdit\" to make new document"' > /dev/null
mac "${id}" 'sleep 3' > /dev/null
screen "${id}" "${work}/before.png" || acc_fail "no picture of the desktop"
succeeds "a tap on the Apple menu is taken" pointer "${id}" '{"actions":[{"kind":"tap","at":{"x":22,"y":12}}]}'
mac "${id}" 'sleep 1' > /dev/null
screen "${id}" "${work}/after.png" || acc_fail "no picture after the tap"
if [[ -s "${work}/before.png" && -s "${work}/after.png" ]] && ! cmp -s "${work}/before.png" "${work}/after.png"; then
  acc_pass "the tap changed the screen; both pictures are in the report"
else
  acc_fail "the tap changed nothing on the screen"
fi
cp "${work}/before.png" "${work}/after.png" "${report_dir}/" 2>/dev/null
refused "a point outside the screen is refused" "outside" \
  pointer "${id}" '{"actions":[{"kind":"tap","at":{"x":1920,"y":12}}]}'
succeeds "the menu is closed with a key" elements "${id}" '{"operation":"keys","text":"","chords":[{"key":"escape","modifiers":[]}]}'
word="agentrun$((RANDOM))"
succeeds "text is typed" elements "${id}" "{\"operation\":\"keys\",\"text\":\"${word}\",\"chords\":[]}"
if elements "${id}" '{"operation":"tree","application":null,"depth":12,"elements":500}' > "${report_dir}/tree.json" 2>> "${report_dir}/cli.log" \
  && grep -qF "${word}" "${report_dir}/tree.json"; then
  acc_pass "the elements of the application in front hold the text"
else
  acc_fail "the elements of the application in front do not hold the text; what was read is in the report"
fi

# --- its life ----------------------------------------------------------------------------------------

own_before=$(own_time "${id}")
paused_at=$(acc_now_ms)
succeeds "paused" tenant pause "${id}"
sleep "${paused_secs}"
succeeds "resumed" tenant resume "${id}"
own_after=$(own_time "${id}")
passed_ms=$(($(acc_now_ms) - paused_at))
if [[ "${own_before}" =~ ^[0-9]+$ && "${own_after}" =~ ^[0-9]+$ ]] && (( own_after >= own_before )) \
  && (( (own_after - own_before) / 1000 <= passed_ms - paused_secs * 1000 )); then
  acc_pass "the guest's own time left the pause out ($(( (own_after - own_before) / 1000 )) ms of ${passed_ms} ms)"
else
  acc_fail "the guest's own time went from ${own_before:-nothing} to ${own_after:-nothing} us over a pause of ${paused_secs} s"
fi
mac_is_whole "${id}" "after a resume"
child=$(fork "${id}" 2>> "${report_dir}/cli.log" | tee -a "${report_dir}/cli.log" | sandbox_ids | grep -vxF "${id}" | head -n 1)
if [[ -n "${child}" ]]; then
  acc_pass "forked ${child}"
  mac_is_whole "${child}" "in a fork"
else
  acc_fail "a running macOS was not forked"
fi
acc_stop_checked node
if start_control; then
  acc_pass "a new control process is ready"
  for one in "${id}" ${child:+"${child}"}; do
    mac_is_whole "${one}" "under a new control process"
    succeeds "${one} is deleted" tenant delete "${one}"
  done
else
  acc_die "the new control process did not become ready: $(tail -n 3 "${report_dir}/node.log" | tr '\n' ' ')"
fi

# --- the startup snapshot ------------------------------------------------------------------------------

started=$(acc_now_ms)
admin POST "/v1/templates/macos/startup" "{\"vcpus\": ${vcpus}, \"mem_mib\": ${mem_mib}}" \
  > "${report_dir}/startup.json" 2>> "${report_dir}/cli.log" \
  || acc_die "no startup snapshot was taken: $(head -c 300 "${report_dir}/startup.json")"
acc_pass "a startup snapshot is taken in $(($(acc_now_ms) - started)) ms (one reading)"
for ((round = 1; round <= creates; round++)); do
  started=$(acc_now_ms)
  id=$(tenant create --template macos --startup -o json 2>> "${report_dir}/cli.log" \
    | tee "${report_dir}/startup-${round}.json" | sandbox_ids | head -n 1)
  took=$(($(acc_now_ms) - started))
  if [[ -z "${id}" ]]; then
    acc_fail "create ${round} from the startup snapshot"
    break
  fi
  acc_pass "create ${round} from the startup snapshot answered in ${took} ms (one reading)"
  mac_is_whole "${id}" "after create ${round}"
  succeeds "create ${round} is deleted" tenant delete "${id}"
done

# --- a guest that nobody touches ------------------------------------------------------------------------

id=$(tenant create --template macos --startup -o json 2>> "${report_dir}/cli.log" | sandbox_ids | head -n 1)
if [[ -n "${id}" ]] && vmm=$(vmm_of "${id}"); then
  if python3 -I scripts/guest-rest.py --pid "${vmm}" --limit "${rest_secs}" --report "${report_dir}/rest.json" \
    >> "${report_dir}/cli.log" 2>&1; then
    acc_pass "a sandbox that nobody touches rests within ${rest_secs} s; the readings are in rest.json"
  else
    acc_fail "a sandbox that nobody touches does not rest within ${rest_secs} s; the readings are in rest.json"
  fi
  succeeds "the session is locked with its keys" elements "${id}" \
    '{"operation":"keys","text":"","chords":[{"key":{"character":"q"},"modifiers":["command","control"]}]}'
  mac "${id}" 'sleep 3' > /dev/null
  refused "a read of the elements says that the session is locked" "locked" \
    elements "${id}" '{"operation":"tree","application":null,"depth":2,"elements":10}'
  succeeds "the last sandbox is deleted" tenant delete "${id}"
else
  acc_fail "no sandbox to leave alone"
fi
