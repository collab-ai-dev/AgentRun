#!/usr/bin/env bash
# The managed cell, end to end: this drill owns every process of a cell.
#
# It stands up `agentrun-store`, `agentrun-api-server` (one or two replicas), `agentrun-admin`, one
# to three managed nodes of three processes each (remote, network, control) and `agentrun-ingress`,
# every one configured from its `deploy/` example by editing keys, every credential generated for
# the run. Two things it proves need the whole cell in its hands: a node restarted while the whole
# control plane is down, and the ticket key rotated through node, ingress and API server.
#
# The default path covers placement, DNS servers a create names, the startup snapshot, recorded
# restores, a silent admitted node, node tags, tickets, connections that outlive a control-process
# restart, the network process's grace and its unit, the lifecycle, vCPU and memory resizes,
# collection, metrics and the kill. Modes add migration, evacuation, toolkits, warm stock, the e2b
# facade, faults, bursts, replicas, host loss, store failures and lifecycle races; the modes that
# end the run do their section and exit, because everything after them restarts or reloads
# processes under configurations their own checks would read as stale.
#
# A step this tree cannot take yet is kept behind `acc_ported` and recorded with `acc_unported`,
# which counts it apart from what passed and what failed: scripts/unported-steps.tsv lists it.
#
# Deliberately no `set -e`: every assertion counts its failure and the run goes on to its teardown.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 2
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh
# shellcheck source=scripts/acceptance-env.sh
source scripts/acceptance-env.sh

usage() {
  cat >&2 <<'EOF'
usage: scripts/managed-cell-acceptance.sh --image FILE --mount DIR --tools IMAGE --rootfs IMAGE
         [--firecracker BIN] [--kernel VMLINUX] [--probe-v4 HOST:PORT] [--probe-v6 [ADDR]:PORT]
         [--dns-resolver ADDR:PORT] [--size SIZE] [--scratch-fs ext4|xfs] [--port-base PORT]
         [--report-dir DIR] [--no-build] [--keep] [--nodes 1|2|3]
         [--collection] [--warm] [--e2b] [--migration] [--live-mounts] [--toolkits]
         [--handoff-stops MIB:DIRTY[:RATE],...] [--deepest-chain] [--pushed-template]
         [--join-warmed [--join-cold]] [--s3-origin] [--toolkit-measure] [--paused-relief]
         [--memory-burst N] [--fault] [--burst [--placement K=V]...] [--replicas] [--host-loss]
         [--store-postgres FILE [--store-replicas]]
         [--store-drill --postgres-stop CMD --postgres-start CMD [--postgres-failover CMD]]
         [--lifecycle-drills] [--tls [--renewals SECS]] [--cloud-hv BIN --cloud-hv-kernel VMLINUX]
         [--tools-envd DRIVE] [--disk-versions [--version-creates N]]
         [--android-kernel VMLINUX --android-oci LAYOUT]

  --image FILE        the scratch filesystem's backing file (made here, removed at the end)
  --mount DIR         where the scratch is mounted: absent or empty, at most 46 bytes
  --firecracker BIN   the prepared Firecracker ($AGENTRUN_FIRECRACKER)
  --kernel VMLINUX    the prepared guest kernel ($AGENTRUN_KERNEL)
  --tools IMAGE       the tools drive, with IMAGE.manifest beside it ($AGENTRUN_TOOLS)
  --rootfs IMAGE      the template's ext4 root ($AGENTRUN_ROOTFS); 4096-byte blocks for --warm,
                      --fault, --burst and --e2b, which register it as a template
  --probe-v4, --probe-v6, --dns-resolver
                      the node's network probes and resolver ($AGENTRUN_PROBE_V4, ...)
  --size SIZE         the scratch's size (16G; 64G with --android-oci)
  --scratch-fs FS     ext4 (default) or xfs, whose reflinks the node uses where it can
  --port-base PORT    the cell's first loopback port (2670 + 1000 x the claimed slot)
  --nodes N           1 to 3 managed nodes (3 with --warm, --migration, --host-loss; else 1)
  --collection        a directory origin and the collector's dry run and observing rounds
  --warm              Redis and an origin, the warm drill, then the tools-release sections (ends)
  --e2b               Redis, an origin and a TLS front on port 443, the e2b drill (ends);
                      needs AGENTRUN_E2B_PYTHON and --tools-envd
  --migration         three nodes, an origin and the migrator: moves, losses, evacuation (ends)
  --live-mounts       an S3 store in a container and live mounts (with --migration, --warm or
                      --e2b)
  --toolkits          an HTTPS source server and the toolkit section (with --migration or --warm)
  --handoff-stops S   a per-move stop table (with --migration); each MIB:DIRTY[:RATE] needs
                      (DIRTY+RATE) x 2 < MIB
  --deepest-chain     a chain climbed to its deepest generation (with --migration)
  --pushed-template   a template pushed to the cell (with --migration on exactly 3 nodes)
  --join-warmed       the last node joins after the warm drill (with --warm --toolkits, >= 2
                      nodes); --join-cold also times a join with no warm-up
  --s3-origin         the origin in an S3 bucket (warm without collection, or migration with a
                      pushed template)
  --toolkit-measure   after --warm --toolkits: bench populations (notes only)
  --paused-relief     a second tenant that archives nothing, and disk pressure (one node)
  --memory-burst N    N <= 16 growing sandboxes at once (16 need --size 64G)
  --fault             the fault drill (ends; one or two nodes)
  --burst             the burst drill (ends); --placement K=V sets [node.placement] keys
  --replicas          Redis, approximate quota and a second API replica (ends)
  --host-loss         the replica drill (ends; >= 2 nodes)
  --store-postgres F  the store on PostgreSQL (F holds the URL), in a schema of the run's own;
                      --store-replicas runs two store replicas behind a TCP proxy
  --store-drill       database failures (ends); needs --store-replicas and the commands
  --lifecycle-drills  races across two replicas and two nodes (ends)
  --disk-versions     a data disk that keeps versions, in a cell of at least two nodes: takes,
                      pages, creates from versions, rules, the calls that are refused, and durable
                      versions on another node and after their sandbox (ends)
  --version-creates N how many sandboxes start from one version, one after the other (6)
  --android-kernel VMLINUX, --android-oci LAYOUT
                      the second of two nodes boots Android: this kernel, and the 64-bit Redroid image
                      that is alone in the layout. Placement by the guest's system, Android through the
                      data plane, what its guests are refused, its startup snapshot, and pauses that
                      stay on the node (ends)
  --tls               every internal hop mutual TLS
  --renewals SECS     under a load of SECS, every certificate of the cell ends after 10 minutes and
                      is renewed each 4 minutes (with --tls; ends)
  --cloud-hv BIN, --cloud-hv-kernel VMLINUX
                      every node on Cloud Hypervisor
  --tools-envd DRIVE  a tools drive carrying envd (its manifest names envd_version=)
  --keep              leave the cell running
EOF
  exit 2
}

refuse() { # <why>: a flag combination this drill does not run
  echo "managed-cell-acceptance: $*" >&2
  usage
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
size=""
scratch_fs="${ACC_SCRATCH_FS:-ext4}"
report_dir=""
build=1
keep=0
port_base=""
nodes=""
collection=0
warm=0
e2b=0
migration=0
live_mounts=0
toolkits=0
handoff_stops=""
deepest_chain=0
pushed_template=0
join_warmed=0
join_cold=0
s3_origin=0
toolkit_measure=0
paused_relief=0
memory_burst=0
fault=0
burst=0
placement=()
replicas_drill=0
host_loss=0
store_postgres=""
store_replicas=0
store_drill=0
pg_stop=""
pg_start=""
pg_failover=""
lifecycle=0
disk_versions=0
version_creates=6
android_kernel=""
android_oci=""
tls=0
renewals=0
cloud_hv=""
cloud_hv_kernel=""
tools_envd=""

need() { # <flag> <count of remaining words>
  (( $2 >= 2 )) || refuse "$1 needs a value"
}

while (( $# > 0 )); do
  case "$1" in
    --image) need "$1" $#; image="$2"; shift 2 ;;
    --mount) need "$1" $#; mount_dir="$2"; shift 2 ;;
    --firecracker) need "$1" $#; firecracker="$2"; shift 2 ;;
    --kernel) need "$1" $#; kernel="$2"; shift 2 ;;
    --tools) need "$1" $#; tools="$2"; shift 2 ;;
    --rootfs) need "$1" $#; rootfs="$2"; shift 2 ;;
    --probe-v4) need "$1" $#; probe_v4="$2"; shift 2 ;;
    --probe-v6) need "$1" $#; probe_v6="$2"; shift 2 ;;
    --dns-resolver) need "$1" $#; dns_resolver="$2"; shift 2 ;;
    --size) need "$1" $#; size="$2"; shift 2 ;;
    --scratch-fs) need "$1" $#; scratch_fs="$2"; shift 2 ;;
    --report-dir) need "$1" $#; report_dir="$2"; shift 2 ;;
    --port-base) need "$1" $#; port_base="$2"; shift 2 ;;
    --no-build) build=0; shift ;;
    --keep) keep=1; shift ;;
    --nodes) need "$1" $#; nodes="$2"; shift 2 ;;
    --collection) collection=1; shift ;;
    --warm) warm=1; shift ;;
    --e2b) e2b=1; shift ;;
    --migration) migration=1; shift ;;
    --live-mounts) live_mounts=1; shift ;;
    --toolkits) toolkits=1; shift ;;
    --handoff-stops) need "$1" $#; handoff_stops="$2"; shift 2 ;;
    --deepest-chain) deepest_chain=1; shift ;;
    --pushed-template) pushed_template=1; shift ;;
    --join-warmed) join_warmed=1; shift ;;
    --join-cold) join_cold=1; shift ;;
    --s3-origin) s3_origin=1; shift ;;
    --toolkit-measure) toolkit_measure=1; shift ;;
    --paused-relief) paused_relief=1; shift ;;
    --memory-burst) need "$1" $#; memory_burst="$2"; shift 2 ;;
    --fault) fault=1; shift ;;
    --burst) burst=1; shift ;;
    --placement) need "$1" $#; placement+=("$2"); shift 2 ;;
    --replicas) replicas_drill=1; shift ;;
    --host-loss) host_loss=1; shift ;;
    --store-postgres) need "$1" $#; store_postgres="$2"; shift 2 ;;
    --store-replicas) store_replicas=1; shift ;;
    --store-drill) store_drill=1; shift ;;
    --postgres-stop) need "$1" $#; pg_stop="$2"; shift 2 ;;
    --postgres-start) need "$1" $#; pg_start="$2"; shift 2 ;;
    --postgres-failover) need "$1" $#; pg_failover="$2"; shift 2 ;;
    --lifecycle-drills) lifecycle=1; shift ;;
    --disk-versions) disk_versions=1; shift ;;
    --version-creates) need "$1" $#; version_creates="$2"; shift 2 ;;
    --android-kernel) need "$1" $#; android_kernel="$2"; shift 2 ;;
    --android-oci) need "$1" $#; android_oci="$2"; shift 2 ;;
    --tls) tls=1; shift ;;
    --renewals) need "$1" $#; renewals="$2"; shift 2 ;;
    --cloud-hv) need "$1" $#; cloud_hv="$2"; shift 2 ;;
    --cloud-hv-kernel) need "$1" $#; cloud_hv_kernel="$2"; shift 2 ;;
    --tools-envd) need "$1" $#; tools_envd="$2"; shift 2 ;;
    -h|--help) usage ;;
    *) refuse "unknown argument: $1" ;;
  esac
done

# Each node's network process runs under the deployed unit, with its descriptor store, so the hot
# upgrade and the unit restart run. ACC_NET_UNIT=0 runs the bare process on a host that has no
# systemd.
export ACC_NET_UNIT="${ACC_NET_UNIT:-1}"

# ---------------------------------------------------------------------------------------------
# Which sections share a cell: the refusals are the specification of it.

android=0
if [[ -n "${android_kernel}" || -n "${android_oci}" ]]; then
  [[ -n "${android_kernel}" && -n "${android_oci}" ]] || refuse "--android-kernel and --android-oci go together"
  android=1
fi
if [[ -z "${nodes}" ]]; then
  if (( warm || migration || host_loss )); then nodes=3; elif (( android )); then nodes=2; else nodes=1; fi
fi
if [[ -z "${size}" ]]; then
  if (( android )); then size=64G; else size=16G; fi
fi
[[ "${nodes}" =~ ^[1-3]$ ]] || refuse "--nodes takes 1 to 3"
[[ "${scratch_fs}" == ext4 || "${scratch_fs}" == xfs ]] || refuse "--scratch-fs takes ext4 or xfs"
if (( collection && nodes > 1 )); then
  collection_skipped=1
  collection=0
else
  collection_skipped=0
fi
(( warm && e2b )) && refuse "--warm and --e2b each end the run"
(( warm && migration )) && refuse "--warm and --migration each end the run"
(( e2b && collection )) && refuse "--e2b ends the run before the collection"
if (( migration )); then
  (( nodes < 2 )) && refuse "--migration needs at least two nodes"
  (( e2b )) && refuse "--migration and --e2b each end the run"
  (( collection )) && refuse "--migration does not run beside the collection"
fi
if (( live_mounts )); then
  (( migration || warm || e2b )) || refuse "--live-mounts runs with --migration, --warm or --e2b"
  (( deepest_chain )) && refuse "--live-mounts does not run beside --deepest-chain"
fi
if (( toolkits )); then
  (( migration || warm )) || refuse "--toolkits runs with --migration or --warm"
  (( live_mounts )) && refuse "--toolkits does not run beside --live-mounts"
  (( deepest_chain )) && refuse "--toolkits does not run beside --deepest-chain"
fi
declare -a stop_rows=()
if [[ -n "${handoff_stops}" ]]; then
  (( migration )) || refuse "--handoff-stops needs --migration"
  IFS=',' read -r -a stop_rows <<< "${handoff_stops}"
  for row in "${stop_rows[@]}"; do
    [[ "${row}" =~ ^([0-9]+):([0-9]+)(:([0-9]+))?$ ]] || refuse "--handoff-stops: ${row} is not MIB:DIRTY[:RATE]"
    stop_mib="${BASH_REMATCH[1]}"
    stop_dirty="${BASH_REMATCH[2]}"
    stop_rate="${BASH_REMATCH[4]:-0}"
    (( (stop_dirty + stop_rate) * 2 < stop_mib )) \
      || refuse "--handoff-stops: ${row} needs (DIRTY+RATE) x 2 < MIB"
  done
fi
(( deepest_chain && ! migration )) && refuse "--deepest-chain needs --migration"
if (( pushed_template )); then
  (( migration && nodes == 3 )) || refuse "--pushed-template needs --migration on exactly 3 nodes"
  (( live_mounts )) && refuse "--pushed-template does not run beside --live-mounts"
fi
if (( join_warmed )); then
  (( warm && toolkits && nodes >= 2 )) || refuse "--join-warmed needs --warm --toolkits and at least two nodes"
fi
(( join_cold && ! join_warmed )) && refuse "--join-cold is only for --join-warmed"
if (( s3_origin )); then
  if ! { (( warm && ! collection )) || (( migration && pushed_template )); }; then
    refuse "--s3-origin runs with --warm (without the collection) or --migration --pushed-template"
  fi
fi
(( toolkit_measure )) && ! (( warm && toolkits )) && refuse "--toolkit-measure needs --warm --toolkits"
if (( paused_relief )); then
  (( nodes > 1 )) && refuse "--paused-relief runs on one node"
  (( warm || e2b || migration )) && refuse "--paused-relief does not run beside --warm, --e2b or --migration"
fi
[[ "${memory_burst}" =~ ^[0-9]+$ ]] || refuse "--memory-burst takes a count"
(( memory_burst <= 16 )) || refuse "--memory-burst takes at most 16"
if (( memory_burst == 16 )); then
  size_gib="$(numfmt --from=iec "${size}" 2>/dev/null || echo 0)"
  (( size_gib >= 64 * 1024 * 1024 * 1024 )) || refuse "--memory-burst 16 needs --size 64G"
fi
if (( fault )); then
  (( nodes > 2 )) && refuse "--fault runs on one or two nodes"
  (( warm || e2b || migration || collection || paused_relief || replicas_drill )) \
    && refuse "--fault ends the run and shares the cell with no other section"
fi
if (( burst )); then
  (( warm || e2b || migration || collection || paused_relief || replicas_drill || fault )) \
    && refuse "--burst ends the run and shares the cell with no other section"
fi
for kv in "${placement[@]}"; do
  [[ "${kv}" =~ ^[a-z_]+=[0-9]+$ ]] || refuse "--placement ${kv} is not K=V"
done
if (( replicas_drill )); then
  (( warm || e2b || migration || collection || paused_relief )) \
    && refuse "--replicas ends the run and shares the cell with no other section"
fi
if (( host_loss )); then
  (( nodes < 2 )) && refuse "--host-loss needs at least two nodes"
  (( warm || e2b || migration || collection || paused_relief || replicas_drill || fault || tls )) \
    && refuse "--host-loss ends the run and runs with no other section and no --tls"
fi
(( store_replicas )) && [[ -z "${store_postgres}" ]] && refuse "--store-replicas needs --store-postgres"
if (( store_drill )); then
  (( store_replicas )) || refuse "--store-drill needs --store-replicas"
  [[ -n "${pg_stop}" && -n "${pg_start}" ]] || refuse "--store-drill needs --postgres-stop and --postgres-start"
else
  [[ -z "${pg_stop}${pg_start}${pg_failover}" ]] || refuse "the --postgres-* commands are only for --store-drill"
fi
[[ "${renewals}" =~ ^[0-9]+$ ]] || refuse "--renewals takes a count of seconds"
if (( renewals )); then
  (( tls )) || refuse "--renewals needs --tls: without it the hops hold no certificate"
  (( renewals >= 900 )) || refuse "--renewals takes at least 900 s: a certificate has to end under the load"
  (( warm || e2b || migration || collection || paused_relief || fault || burst || replicas_drill \
     || host_loss || store_drill || lifecycle )) && refuse "--renewals ends the run and shares the cell with no other drill"
fi
if (( lifecycle )); then
  (( nodes < 2 )) && refuse "--lifecycle-drills needs at least two nodes"
  (( warm || e2b || migration || collection || paused_relief || fault || burst || replicas_drill \
     || host_loss || store_drill )) && refuse "--lifecycle-drills ends the run and shares the cell with no other drill"
fi
if [[ -n "${cloud_hv}" || -n "${cloud_hv_kernel}" ]]; then
  [[ -n "${cloud_hv}" && -n "${cloud_hv_kernel}" ]] || refuse "--cloud-hv needs --cloud-hv-kernel"
fi
if (( e2b )); then
  [[ -n "${tools_envd}" ]] || refuse "--e2b needs --tools-envd"
  [[ -n "${AGENTRUN_E2B_PYTHON:-}" ]] || refuse "--e2b needs AGENTRUN_E2B_PYTHON: a Python holding the qualified SDK"
fi
if [[ -n "${port_base}" ]]; then
  [[ "${port_base}" =~ ^[0-9]+$ ]] && (( port_base > 0 )) || refuse "--port-base takes a positive port"
fi
if (( disk_versions )); then
  (( nodes < 2 )) && refuse "--disk-versions needs at least two nodes"
  (( collection || warm || e2b || migration || fault || burst || replicas_drill || host_loss \
     || store_drill || lifecycle || renewals )) && refuse "--disk-versions ends the run and shares the cell with no other drill"
  [[ "${version_creates}" =~ ^[1-9][0-9]?$ ]] || refuse "--version-creates takes 1 to 99"
fi
if (( android )); then
  (( nodes == 2 )) || refuse "--android-oci runs on two nodes, one of Linux guests and one of Android"
  [[ -z "${cloud_hv}" ]] || refuse "--android-oci runs on Firecracker, which alone boots Android"
  (( collection || warm || e2b || migration || paused_relief || fault || burst || replicas_drill || host_loss \
     || store_drill || lifecycle || renewals || disk_versions || tls )) \
    && refuse "--android-oci ends the run and shares the cell with no other drill"
fi
# A second API replica: the replicas section, the lifecycle races and the store drill's replicas.
api_replicas=0
(( replicas_drill || lifecycle )) && api_replicas=1
# Redis: warm stock, the e2b facade's shared directory, the replicas section.
redis=0
(( warm || e2b || replicas_drill )) && redis=1
# An origin: every mode that archives, moves or shares templates across nodes.
origin=0
(( collection || warm || e2b || migration || lifecycle || store_drill || fault || burst || host_loss \
   || replicas_drill || paused_relief || disk_versions || android )) && origin=1
acc_args_checked

# ---------------------------------------------------------------------------------------------
# Planes, ports and the report.

acc_slot_claim "${nodes}"
(( e2b )) && acc_slot_hold port-443
[[ -n "${port_base}" ]] || port_base="$(acc_slot_port 2670)"
# Two runs may follow each other on one database at the same ports.
store_schema="acc_cell_${port_base}_${EPOCHSECONDS}"
for required in image mount_dir tools rootfs; do
  [[ -n "${!required}" ]] || refuse "--${required//_dir/} is required"
done
[[ -n "${cloud_hv}" || -n "${firecracker}" ]] || refuse "--firecracker is required"
[[ -n "${cloud_hv}" || -n "${kernel}" ]] || refuse "--kernel is required"
for required in probe_v4 probe_v6 dns_resolver; do
  [[ -n "${!required}" ]] || refuse "--${required//_/-} is required"
done
(( ${#mount_dir} <= 46 )) || refuse "--mount is at most 46 bytes"
last_port=$(( port_base + 13 + 3 * (nodes - 1) + 20 + nodes ))
(( last_port < 65536 )) || refuse "--port-base ${port_base} leaves the cell's last port above 65535"
[[ -n "${report_dir}" ]] || report_dir="$(mktemp -d /tmp/managed-cell-acceptance.XXXXXX)"
acc_report_init "${report_dir}"
report_dir="$(cd "${report_dir}" && pwd)"

api_port="${port_base}"
store_port=$(( port_base + 1 ))
proxy_port=$(( port_base + 4 ))
redis_port=$(( port_base + 6 ))
admin_metrics_port=$(( port_base + 7 ))
proxy_metrics_port=$(( port_base + 8 ))
api2_port=$(( port_base + 9 + 3 * (nodes - 1) ))
store_a_port=$(( api2_port + 1 ))
store_b_port=$(( api2_port + 2 ))
s3_port=$(( port_base + 12 + 3 * (nodes - 1) ))
toolkit_port=$(( port_base + 13 + 3 * (nodes - 1) ))
# Each node's range provider, which serves its peers: past the table above, one a node.
range_port_base=$(( port_base + 20 ))
node_api_port() { # <index>
  if (( $1 == 0 )); then echo $(( port_base + 2 )); else echo $(( port_base + 9 + 3 * ($1 - 1) )); fi
}
node_fact_port() {
  if (( $1 == 0 )); then echo $(( port_base + 3 )); else echo $(( port_base + 10 + 3 * ($1 - 1) )); fi
}
node_ingress_port() {
  if (( $1 == 0 )); then echo $(( port_base + 5 )); else echo $(( port_base + 11 + 3 * ($1 - 1) )); fi
}
node_stem() { if (( $1 == 0 )); then echo node; else echo "node-$(( $1 + 1 ))"; fi; }
node_link() { if (( $1 == 0 )); then echo "/run/ar-cell-${port_base}"; else echo "/run/ar-cell-${port_base}-$(( $1 + 1 ))"; fi; }
node_log() { if (( $1 == 0 )); then echo "${report_dir}/node.log"; else echo "${report_dir}/$(node_stem "$1").log"; fi; }
remote_log() { if (( $1 == 0 )); then echo "${report_dir}/remote.log"; else echo "${report_dir}/$(node_stem "$1")-remote.log"; fi; }
net_log() { if (( $1 == 0 )); then echo "${report_dir}/net.log"; else echo "${report_dir}/$(node_stem "$1")-net.log"; fi; }
peer_imports() { # <index>: the closures the node's remote process logged importing from a peer
  local log
  log="$(remote_log "$1")"
  [[ -f "${log}" ]] || { echo 0; return; }
  acc_log_plain "${log}" | grep -cF "a closure was imported from a peer"
}
node_toml() { echo "${config_dir}/$(node_stem "$1").toml"; }
node_system_dir() { # <index>
  acc_toml_get "$(node_toml "$1")" node system_dir "$(node_link "$1")"
}
node_data_dir() { # <index>: the node's first data directory
  local dirs
  dirs="$(acc_toml_get "$(node_toml "$1")" node data_dirs '[]')"
  python3 -c 'import json, sys; d = json.loads(sys.argv[1]); print(d[0] if d else sys.argv[2])' "${dirs}" "$(node_link "$1")"
}
node_run() { echo "${mount_dir}/$(node_stem "$1")/run"; }
node_url() { echo "${node_scheme}://127.0.0.1:$(node_api_port "$1")"; }
node_ingress_url() { echo "${ingress_scheme}://127.0.0.1:$(node_ingress_port "$1")"; }

bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"
secrets="${mount_dir}/secrets"
config_dir="${mount_dir}/config"
certs="${mount_dir}/certs"
work="${mount_dir}/work"
origin_dir="${mount_dir}/origin"
tenant="${AGENTRUN_TENANT:-accept01}"
local_tenant="${tenant}-local"
e2b_prefix="/e2b"
e2b_domain="${CELL_E2B_DOMAIN:-sdk.localhost}"
redis_prefix="acc"
origin_id="cell-origin"
api_scheme=http
node_scheme=http
ingress_scheme=http
store_scheme=http
if (( tls )); then api_scheme=https; node_scheme=https; ingress_scheme=https; store_scheme=https; fi
api_url="${api_scheme}://127.0.0.1:${api_port}"
api2_url="${api_scheme}://127.0.0.1:${api2_port}"
store_url="${store_scheme}://127.0.0.1:${store_port}"
proxy_url="http://127.0.0.1:${proxy_port}"
default_vcpus=2
default_mem_mib=512
template_backend="${ACC_TEMPLATE_BACKEND:-firecracker}"
[[ -n "${cloud_hv}" ]] && template_backend=cloud-hv
# The node file's own template is declared on the backend the node links: the library reads it
# from the environment.
export ACC_TEMPLATE_BACKEND="${template_backend}"
read -r guest_profile adapter_version <<< "$(acc_native_profile)"
adapter_version="${adapter_version:-1}"

acc_note "managed cell: ${nodes} node(s), port base ${port_base}, slot ${ACC_SLOT:-0}, report ${report_dir}"
acc_note "modes: collection=${collection} warm=${warm} e2b=${e2b} migration=${migration} live-mounts=${live_mounts} toolkits=${toolkits} fault=${fault} burst=${burst} replicas=${replicas_drill} host-loss=${host_loss} lifecycle=${lifecycle} disk-versions=${disk_versions} android=${android} store-drill=${store_drill} tls=${tls} cloud-hv=${cloud_hv:+1}"
(( collection_skipped )) && acc_skip "--collection: the collection runs on one node only"

# ---------------------------------------------------------------------------------------------
# What the host must have, and the inputs proved.

host_tools=(curl openssl python3 fuser ss mount ip nft nsenter getent systemctl)
(( android )) && host_tools+=(e2fsck)
(( redis )) && host_tools+=(redis-server redis-cli)
(( live_mounts || s3_origin )) && host_tools+=(docker)
acc_require_host "${host_tools[@]}"
if [[ -n "${cloud_hv}" ]]; then
  acc_require_cloud_hypervisor "${cloud_hv}" "${cloud_hv_kernel}"
  cloud_hv="$(readlink -f "${ACC_CLOUD_HYPERVISOR:-${cloud_hv}}")"
  cloud_hv_kernel="$(readlink -f "${ACC_CLOUD_HYPERVISOR_KERNEL:-${cloud_hv_kernel}}")"
  vmm_binary="${cloud_hv}"
else
  acc_require_agentrun_runtime "${firecracker}" "${kernel}" "${android_kernel}"
  (( android )) && android_kernel="$(readlink -f "${ACC_ANDROID_KERNEL}")"
  firecracker="$(readlink -f "${ACC_FIRECRACKER:-${firecracker}}")"
  kernel="$(readlink -f "${ACC_KERNEL:-${kernel}}")"
  vmm_binary="${firecracker}"
fi
acc_require_file "--tools" "${tools}"
acc_require_file "--tools manifest" "${tools}.manifest"
acc_require_file "--rootfs" "${rootfs}"
(( android )) && acc_require_file "--android-oci" "${android_oci}/index.json"
acc_require_socket_fit "${mount_dir}"
[[ -n "${store_postgres}" ]] && acc_require_file "--store-postgres" "${store_postgres}"
if [[ -n "${tools_envd}" ]]; then
  acc_require_file "--tools-envd" "${tools_envd}"
  grep -q '^envd_version=' "${tools_envd}.manifest" 2>/dev/null \
    || acc_die "--tools-envd: ${tools_envd}.manifest names no envd_version="
fi
if (( warm || fault || burst || e2b || android )); then
  rootfs_block="$(dumpe2fs -h "${rootfs}" 2>/dev/null | awk -F: '/^Block size/ { gsub(/ /, "", $2); print $2 }')"
  [[ "${rootfs_block:-4096}" == 4096 ]] \
    || acc_die "--rootfs is in ${rootfs_block}-byte blocks; a registered template needs 4096"
  (( $(stat -c %s "${rootfs}") % 4096 == 0 )) || acc_die "--rootfs is not a whole number of 4096-byte blocks"
fi
if (( e2b )); then
  "${AGENTRUN_E2B_PYTHON}" -c 'import e2b' 2>/dev/null \
    || acc_die "AGENTRUN_E2B_PYTHON (${AGENTRUN_E2B_PYTHON}) holds no e2b package"
fi
for (( k = 0; k < nodes; k++ )); do
  for port in $(node_api_port "$k") $(node_fact_port "$k") $(node_ingress_port "$k") $(( range_port_base + k )); do
    acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
  done
done
for port in "${api_port}" "${store_port}" "${proxy_port}" "${redis_port}" "${admin_metrics_port}" \
  "${proxy_metrics_port}" "${api2_port}" "${store_a_port}" "${store_b_port}" "${s3_port}" "${toolkit_port}"; do
  acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
done
(( e2b )) && { acc_port_free 443 || acc_die "port 443 is in use; the e2b drill's TLS front needs it"; }
for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  acc_reachable "${target}" || acc_die "${target} is not reachable; creates would be refused"
done
if (( build )); then
  if ! cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-cli \
      -p agentrun-cp-api -p agentrun-cp-store -p agentrun-cp-admin -p agentrun-cp-collector \
      -p agentrun-dp-ingress -p agentrun-bench > "${report_dir}/build.log" 2>&1; then
    acc_die "release build failed: $(tail -3 "${report_dir}/build.log" | tr '\n' ' ')"
  fi
fi
for binary in agentrund agentrun agentrun-api-server agentrun-store agentrun-admin agentrun-collector \
  agentrun-ingress agentrun-remote-image agentrun-oci-template; do
  acc_require_file "${binary}" "${bin}/${binary}"
done

# ---------------------------------------------------------------------------------------------
# Helpers: JSON, HTTP, polling.

jv() { # <file|-> <dotted path>: one value; strings bare, everything else as JSON; empty when absent
  python3 -c '
import json, sys
source = sys.stdin if sys.argv[1] == "-" else open(sys.argv[1])
try:
    value = json.load(source)
except Exception:
    sys.exit(0)
for part in [p for p in sys.argv[2].split(".") if p]:
    try:
        if isinstance(value, list):
            value = value[int(part)]
        elif isinstance(value, dict):
            value = value[part]
        else:
            sys.exit(0)
    except (KeyError, IndexError, ValueError):
        sys.exit(0)
print(value if isinstance(value, str) else json.dumps(value))
' "$1" "${2-}"
}

jpy() { # <file|-> <python expression over `d`>: prints its value
  python3 -c '
import json, sys
source = sys.stdin if sys.argv[1] == "-" else open(sys.argv[1])
try:
    d = json.load(source)
except Exception:
    d = None
try:
    v = eval(sys.argv[2], {"d": d, "len": len, "any": any, "all": all, "sorted": sorted, "set": set})
except Exception:
    v = ""
print(v if isinstance(v, str) else json.dumps(v))
' "$1" "$2"
}

tls_args() { # <url>: what curl needs to speak to a TLS listener of the cell
  if [[ "$1" == https://* ]]; then
    printf '%s\n' --cacert "${certs}/ca.crt"
    if [[ -f "${certs}/drill.crt" ]]; then
      printf '%s\n' --cert "${certs}/drill.crt" --key "${certs}/drill.key"
    fi
  fi
}

mc_http() { # <out-file> <method> <url> <token-file|-> [body] [curl args...]: prints the status
  local out="$1" method="$2" url="$3" token="$4" body="${5-}"
  if (( $# >= 5 )); then shift 5; else shift $#; fi
  local -a args=(-sS -o "${out}" -w '%{http_code}' -X "${method}" --max-time "${MC_TIMEOUT:-150}")
  if [[ "${token}" != "-" ]]; then
    args+=(-H "Authorization: Bearer $(cat "${token}")")
  fi
  if [[ -n "${body}" ]]; then
    args+=(-H "content-type: application/json" --data-binary "${body}")
  fi
  # Every public mutation but a create names its operation by a key; a resend under the same key
  # (MC_KEY) replays the first answer. A route that takes none ignores it.
  if [[ "${method}" != GET ]]; then
    args+=(-H "Idempotency-Key: ${MC_KEY:-mc-$(acc_now_ms)-${RANDOM}${RANDOM}}")
  fi
  mapfile -t -O "${#args[@]}" args < <(tls_args "${url}")
  : > "${out}"
  curl "${args[@]}" "$@" "${url}" 2>> "${report_dir}/curl.log" || true
}

last="${work:-/tmp}/last.json"
api() { # <method> <path> [body]: as the tenant; the answer is in ${last}
  mc_http "${last}" "$1" "${api_url}$2" "${secrets}/tenant-token" "${3-}"
}
api_on() { # <base-url> <token-file> <method> <path> [body]
  mc_http "${last}" "$3" "$1$4" "$2" "${5-}"
}
store_call() { # <token-file> <method> <path> [body]
  mc_http "${last}" "$2" "${store_url}$3" "$1" "${4-}"
}
node_admin() { # <index> <method> <path> [body]: the node's admin routes
  mc_http "${last}" "$2" "$(node_url "$1")$3" "${secrets}/admin-token" "${4-}"
}
node_network() { # <index>: what the node's network holds, with the slots of its runs
  [[ "$(node_admin "$1" GET "/v1/network?slots=true&limit=500")" == 200 ]] && answer
}
node_control() { # <index> <method> <path> [body]: the node's control token
  mc_http "${last}" "$2" "$(node_url "$1")$3" "${secrets}/$(node_stem "$1")-control-token" "${4-}"
}
migrator() { # <method> <path> [body]
  mc_http "${last}" "$1" "${api_url}$2" "${secrets}/migrator-token" "${3-}"
}

answer() { cat "${last}"; }
field() { jv "${last}" "$1"; }

mc_until() { # <secs> <command...>: retries each second until the command succeeds
  local secs="$1" deadline
  shift
  deadline=$(( $(acc_now_ms) + secs * 1000 ))
  while true; do
    "$@" && return 0
    (( $(acc_now_ms) >= deadline )) && return 1
    sleep 1
  done
}

mc_until_fast() { # <secs> <command...>: as mc_until, every 200 ms
  local secs="$1" deadline
  shift
  deadline=$(( $(acc_now_ms) + secs * 1000 ))
  while true; do
    "$@" && return 0
    (( $(acc_now_ms) >= deadline )) && return 1
    sleep 0.2
  done
}

check() { # <description> <command...>: a step that passes when the command succeeds
  local description="$1"
  shift
  if "$@"; then acc_pass "${description}"; else acc_fail "${description}"; fi
}

status_is() { # <description> <expected status code> <actual>: one exact code, never a choice of codes
  # Returns non-zero on any other code, so a step that cannot go on past a refusal stops there.
  if [[ ! "$2" =~ ^[0-9]{3}$ ]]; then
    acc_fail "$1: a status check names one code, not ${2}"
    return 1
  fi
  if [[ "$3" == "$2" ]]; then
    acc_pass "$1 ($3)"
  else
    acc_fail "$1: expected $2, got $3: $(head -c 400 "${last}" 2>/dev/null)"
    return 1
  fi
}

uid_of_run() { acc_uuid_v7; }

pid_file_of() { # <process name>: the pid file acc_start recorded for it
  local name="$1" candidate
  for candidate in "${ACC_RUN_DIR:-}/${name}.pid" "${report_dir}/${name}.pid" "${report_dir}/run/${name}.pid" \
    "${ACC_PID_DIR:-}/${name}.pid"; do
    [[ -s "${candidate}" ]] && { echo "${candidate}"; return 0; }
  done
  echo "${report_dir}/${name}.pid"
}
pid_of() { # <process name>: its pid, the first word of its record (its start time follows)
  awk '{ print $1; exit }' "$(pid_file_of "$1")" 2>/dev/null
}

unit_of_pid() { # <pid>: the systemd service a process runs in, from its cgroup
  sed -n 's#.*/\([^/]*\.service\)$#\1#p' "/proc/$1/cgroup" 2>/dev/null | tail -1
}

mc_log_has() { # <log> <fixed text>
  acc_log_plain "$1" 2>/dev/null | acc_input_has "$2"
}
node_lines() { # <index> <fixed text> [another]: the lines of the node's control log that hold each
  acc_log_plain "$(node_log "$1")" 2>/dev/null | grep -F -- "$2" | grep -F -- "${3-}"
}
line_field() { # <name>: the field's value in each log line on standard input, without its quotes
  sed -nE "s/.* $1=\"?([^ \"]*)\"?.*/\1/p"
}
mc_logs_have() { # <fixed text>: some node's control log holds it
  local k
  for (( k = 0; k < nodes; k++ )); do
    mc_log_has "$(node_log "$k")" "$1" && return 0
  done
  return 1
}

metric_value() { # <exposition file> <family> [label filter]: the sum of the family's samples
  python3 - "$1" "$2" "${3-}" <<'PY'
import re, sys
path, family, want = sys.argv[1], sys.argv[2], sys.argv[3]
total, seen = 0.0, False
try:
    lines = open(path).read().splitlines()
except OSError:
    lines = []
for line in lines:
    if line.startswith("#") or not line.strip():
        continue
    m = re.match(r"^([a-zA-Z_:][a-zA-Z0-9_:]*)(\{[^}]*\})?\s+(\S+)", line)
    if not m or m.group(1) != family:
        continue
    if want and want not in (m.group(2) or ""):
        continue
    try:
        total += float(m.group(3))
        seen = True
    except ValueError:
        pass
print(int(total) if seen and total == int(total) else (total if seen else ""))
PY
}

series_in() { # <exposition file> <series>: its value; empty when the file has none
  awk -v name="$2" '$1 == name { print $2 }' "$1"
}

declares_families() { # <exposition file> <family...>: every family is declared
  local file="$1" family missing=()
  shift
  for family in "$@"; do
    grep -qE "^# TYPE ${family} " "${file}" || missing+=("${family}")
  done
  if (( ${#missing[@]} > 0 )); then
    echo "${missing[*]}"
    return 1
  fi
}

# ---------------------------------------------------------------------------------------------
# Sandboxes.

create() { # <body> [out-file]: one create as the tenant; prints the status
  mc_http "${2:-${last}}" POST "${api_url}/v1/sandboxes" "${secrets}/tenant-token" "$1"
}

create_retried() { # <body> <secs>: retried until 201 (a cell that just started may refuse); id in ${last}
  local body="$1" secs="$2" deadline status
  deadline=$(( $(acc_now_ms) + secs * 1000 ))
  while true; do
    status="$(create "${body}")"
    [[ "${status}" == 201 ]] && { echo 201; return 0; }
    (( $(acc_now_ms) >= deadline )) && { echo "${status}"; return 1; }
    sleep 2
  done
}

boot_body() { # [vcpus] [mem] [extra JSON members, comma-led]
  printf '{"source":{"kind":"boot","template":"acceptance","vcpus":%s,"mem_mib":%s}%s}' \
    "${1:-${default_vcpus}}" "${2:-${default_mem_mib}}" "${3-}"
}
restore_body() { # [extra JSON members, comma-led]: a restore of the template's startup checkpoint
  printf '{"source":{"kind":"restore","from":{"kind":"startup"},"template":"acceptance"}%s}' "${1-}"
}

new_sandbox() { # <body>: creates; prints the sandbox ID, or nothing
  local status
  status="$(create "$1")"
  [[ "${status}" == 201 ]] || { echo "create answered ${status}: $(head -c 300 "${last}")" >> "${report_dir}/creates.log"; return 1; }
  jv "${last}" sandbox_id
}

sandbox_get() { # <id>: the record in ${last}; prints the status
  api GET "/v1/sandboxes/$1"
}
state_of() { # <id>
  sandbox_get "$1" > /dev/null
  jv "${last}" state
}
state_is() { [[ "$(state_of "$1")" == "$2" ]]; }
wait_state() { # <id> <state> <secs>
  mc_until "$3" state_is "$1" "$2"
}
kill_sandbox() { # <id>: prints the status
  api DELETE "/v1/sandboxes/$1"
}
empty_body='{}'
pause() { # <id> [body]
  api POST "/v1/sandboxes/$1:pause" "${2:-${empty_body}}"
}
resume() { # <id> [body]
  api POST "/v1/sandboxes/$1:resume" "${2:-${empty_body}}"
}
resize() { # <id> <body>
  api POST "/v1/sandboxes/$1:resize" "$2"
}
running_count() { # the tenant's running sandboxes the list answers
  api GET "/v1/sandboxes?state=running&limit=1000" > /dev/null
  jpy "${last}" 'len(d["sandboxes"]) if d else -1'
}
listed_count() {
  api GET "/v1/sandboxes?limit=1000" > /dev/null
  jpy "${last}" 'len(d["sandboxes"]) if d else -1'
}

node_index_of_id() { # <node id>: its index in the cell, or nothing
  local k
  for (( k = 0; k < nodes; k++ )); do
    [[ "${node_ids[k]}" == "$1" ]] && { echo "$k"; return 0; }
  done
  return 1
}

anchor() { # <id>: the store's anchor of a sandbox, in ${last}; prints the status
  store_call "${secrets}/store-token" GET "/internal/v1/anchors/$1"
}
anchor_owner() { anchor "$1" > /dev/null; jv "${last}" owner.node_id; }

owner_index() { # <id>: the index of the node that owns a running sandbox
  local owner
  owner="$(anchor_owner "$1")"
  if [[ -n "${owner}" ]]; then
    node_index_of_id "${owner}" && return 0
  fi
  local endpoint port k
  sandbox_get "$1" > /dev/null
  endpoint="$(jv "${last}" data_plane.endpoint)"
  port="${endpoint##*:}"
  port="${port%%/*}"
  for (( k = 0; k < nodes; k++ )); do
    [[ "$(node_ingress_port "$k")" == "${port}" ]] && { echo "$k"; return 0; }
  done
  return 1
}

node_record_state() { # <index> <id>: the sandbox's state on that node's control API, or its status
  local status
  status="$(node_control "$1" GET "/internal/v1/sandboxes/$2?tenant_id=${tenant_id}")"
  if [[ "${status}" == 200 ]]; then jv "${last}" state; else echo "${status}"; fi
}

# ---------------------------------------------------------------------------------------------
# Tickets and the data plane.

mint_connect() { # <id>: a connect ticket the API server signs (ConnectTicket.ticket)
  local out="${work}/connect.$$.$RANDOM.json" status
  status="$(mc_http "${out}" POST "${api_url}/v1/sandboxes/$1/connect" "${secrets}/tenant-token" '{}')"
  if [[ "${status}" == 200 || "${status}" == 201 ]]; then jv "${out}" ticket; fi
  rm -f "${out}"
}

mint_ingress() { # <id> [port]: an ingress ticket's URL (IngressTicket.url)
  local out="${work}/ingress.$$.$RANDOM.json" status
  status="$(mc_http "${out}" POST "${api_url}/v1/sandboxes/$1/ingress" "${secrets}/tenant-token" \
    "{\"port\":${2:-8080},\"ttl_secs\":${MC_INGRESS_TTL:-1800}}")"
  if [[ "${status}" == 200 || "${status}" == 201 ]]; then jv "${out}" url; fi
  rm -f "${out}"
}

kid_of() { # <ticket or capability URL>: the kid its claims name
  python3 - "$1" <<'PY'
import base64, json, sys
text = sys.argv[1]
if "cap=" in text:
    text = text.split("cap=", 1)[1].split("&", 1)[0]
parts = text.split(".")
try:
    claims = parts[1] + "=" * (-len(parts[1]) % 4)
    print(json.loads(base64.urlsafe_b64decode(claims))["kid"])
except Exception:
    print("")
PY
}

tamper() { # <ticket or URL>: one character flipped at len - 20 (A <-> B), inside the signature
  python3 - "$1" <<'PY'
import sys
text = sys.argv[1]
i = len(text) - 20
c = text[i]
flipped = "B" if c == "A" else "A"
print(text[:i] + flipped + text[i + 1:])
PY
}

upgrade_status() { # <node index> <id> <ticket>: the status of an agent upgrade at the node
  local url
  url="$(node_ingress_url "$1")/v1/sandboxes/$2/agent"
  local -a args=(--http1.1 -sS -o /dev/null -w '%{http_code}' --max-time 5
    -H "Authorization: Bearer $3" -H "Connection: upgrade" -H "Upgrade: agentrun-vsock")
  mapfile -t -O "${#args[@]}" args < <(tls_args "${url}")
  curl "${args[@]}" "${url}" 2>/dev/null || true
}
upgraded() { [[ "$(upgrade_status "$@")" == 101 ]]; }
# A ticket that is not believed, and no other refusal: a node that answers 503 to everything has
# checked no ticket.
unbelieved_upgrade() { [[ "$(upgrade_status "$@")" == 401 ]]; }
ingress_status() { # <capability URL>: what the public ingress answers
  curl -sS -o /dev/null -w '%{http_code}' --max-time 10 "$1" 2>/dev/null || true
}
guest_put() { # <id> <guest path> <local file>: copies a file into the guest
  guest "$1" "python3 -c 'import base64, sys; open(sys.argv[1], \"wb\").write(base64.b64decode(sys.argv[2]))' '$2' '$(base64 -w0 < "$3")'"
}
serve_http() { # <id>: starts the guest's HTTP server on port 8080, whose answers name themselves
  guest_put "$1" /tmp/public-path.py scripts/public-path.py > /dev/null
  guest "$1" 'nohup python3 /tmp/public-path.py serve --port 8080 > /tmp/public-path.log 2>&1 < /dev/null &' > /dev/null
  mc_until 30 eval "guest '$1' 'cat /tmp/public-path.log' | grep -q ready" \
    || acc_fail "the HTTP server of $1 did not start: $(guest "$1" 'cat /tmp/public-path.log' | tr '\r\n' '  ')"
}
guest_get() { python3 scripts/public-path.py get "$1" 2>/dev/null; }
through() { [[ "$(guest_get "$1")" == "200 guest" ]]; }   # the guest itself answered
unavailable() { [[ "$(ingress_status "$1")" == 503 ]]; }
proxy_count() { # <series>: its value at the proxy; 0 when it was never counted
  mc_http "${work}/proxy-count.prom" GET "http://127.0.0.1:${proxy_metrics_port}/metrics" - > /dev/null
  local value
  value="$(series_in "${work}/proxy-count.prom" "$1")"
  echo "${value:-0}"
}
stopped() { [[ "$(ingress_status "$1")" =~ ^(401|403)$ ]]; }
gone() { [[ "$(ingress_status "$1")" == 410 ]]; }

wire_version() { # the agent wire this tree speaks: <major>.<minor>
  sed -nE 's/.*CURRENT: GuestWireVersion = GuestWireVersion \{ major: ([0-9]+), minor: ([0-9]+) \}.*/\1.\2/p' \
    crates/common/guest-wire/src/version.rs | head -1
}

write_hold_connection() { # the raw agent-wire holder, written once
  cat > "${work}/hold_connection.py" <<'PY'
"""Holds an agent connection: the upgrade, a hello, then every frame's op with its arrival time."""
import json, socket, ssl, sys, time

host, port, sandbox, ticket, wire, log = sys.argv[1:7]
tls = sys.argv[7] if len(sys.argv) > 7 else ""
raw = socket.create_connection((host, int(port)), timeout=10)
if tls:
    ca, cert, key = tls.split(",")
    context = ssl.create_default_context(cafile=ca)
    context.load_cert_chain(cert, key)
    raw = context.wrap_socket(raw, server_hostname="localhost")
request = (
    f"GET /v1/sandboxes/{sandbox}/agent HTTP/1.1\r\nHost: {host}:{port}\r\n"
    f"Authorization: Bearer {ticket}\r\nConnection: upgrade\r\nUpgrade: agentrun-vsock\r\n\r\n"
)
raw.sendall(request.encode())
head = b""
while b"\r\n\r\n" not in head:
    chunk = raw.recv(1)
    if not chunk:
        print("closed before the upgrade", flush=True)
        sys.exit(1)
    head += chunk
status = head.split(b" ", 2)[1].decode()
out = open(log, "a", buffering=1)
out.write(f"{time.time():.3f} upgrade {status}\n")
if status != "101":
    sys.exit(1)


def varint(n):
    b = bytearray()
    while True:
        byte = n & 0x7F
        n >>= 7
        if n:
            b.append(byte | 0x80)
        else:
            b.append(byte)
            return bytes(b)


def frame(control):
    body = json.dumps(control, separators=(",", ":")).encode()
    envelope = b"\x0a" + varint(len(body)) + body
    return len(envelope).to_bytes(4, "big") + envelope


def read_exact(n):
    global spoke
    data = b""
    while len(data) < n:
        # Both ends say that they are there; the node ends a connection whose client is silent.
        if time.monotonic() - spoke >= 15:
            raw.sendall(frame({"op": "keepalive"}))
            spoke = time.monotonic()
        try:
            chunk = raw.recv(n - len(data))
        except TimeoutError:
            continue
        if not chunk:
            raise EOFError
        data += chunk
    return data


raw.sendall(frame({"op": "hello", "wire": wire}))
spoke = time.monotonic()
raw.settimeout(5)
try:
    while True:
        length = int.from_bytes(read_exact(4), "big")
        envelope = read_exact(length)
        op = "?"
        if envelope[:1] == b"\x0a":
            shift, size, i = 0, 0, 1
            while True:
                byte = envelope[i]
                size |= (byte & 0x7F) << shift
                i += 1
                if not byte & 0x80:
                    break
                shift += 7
            try:
                op = json.loads(envelope[i:i + size]).get("op", "?")
            except ValueError:
                op = "unreadable"
        out.write(f"{time.time():.3f} {op}\n")
except (EOFError, OSError) as error:
    out.write(f"{time.time():.3f} closed {type(error).__name__}\n")
PY
}

hold_connection() { # <node index> <id> <log>: starts a holder in the background; prints its pid
  local ticket tls_spec=""
  ticket="$(mint_connect "$2")"
  if (( tls )); then tls_spec="${certs}/ca.crt,${certs}/drill.crt,${certs}/drill.key"; fi
  python3 "${work}/hold_connection.py" 127.0.0.1 "$(node_ingress_port "$1")" "$2" "${ticket}" \
    "$(wire_version)" "$3" ${tls_spec:+"${tls_spec}"} >> "${report_dir}/hold.log" 2>&1 &
  echo $!
}

held_through() { # <log> <epoch seconds>: a frame other than the upgrade arrived after that time
  awk -v after="$2" '$1 > after && $2 != "upgrade" && $2 != "closed" { found = 1 } END { exit !found }' "$1"
}
held_open() { # <log>: the connection was made and has not ended
  awk '$2 == "upgrade" { made = $3 == "101" } $2 == "closed" { ended = 1 } END { exit !(made && !ended) }' "$1"
}

write_dial_through() {
  cat > "${work}/dial_through.py" <<'PY'
"""Dials fresh upgrade connections one after another for a while and logs each outcome."""
import socket, ssl, sys, time

host, port, sandbox, ticket, secs, log = sys.argv[1:7]
tls = sys.argv[7] if len(sys.argv) > 7 else ""
end = time.time() + float(secs)
context = None
if tls:
    ca, cert, key = tls.split(",")
    context = ssl.create_default_context(cafile=ca)
    context.load_cert_chain(cert, key)
request = (
    f"GET /v1/sandboxes/{sandbox}/agent HTTP/1.1\r\nHost: {host}:{port}\r\n"
    f"Authorization: Bearer {ticket}\r\nConnection: upgrade\r\nUpgrade: agentrun-vsock\r\n\r\n"
).encode()
with open(log, "w", buffering=1) as out:
    while time.time() < end:
        began = time.time()
        try:
            s = socket.create_connection((host, int(port)), timeout=5)
            if context:
                s = context.wrap_socket(s, server_hostname="localhost")
            s.settimeout(5)
            s.sendall(request)
            head = b""
            while b"\r\n" not in head:
                chunk = s.recv(64)
                if not chunk:
                    break
                head += chunk
            outcome = head.split(b" ", 2)[1].decode() if head.startswith(b"HTTP/") else "closed"
            s.close()
        except OSError as error:
            outcome = type(error).__name__
        took = time.time() - began
        out.write(f"{began:.3f} {took:.3f} {outcome}\n")
        time.sleep(max(0.05 - took, 0) + 0.05)
PY
}

# ---------------------------------------------------------------------------------------------
# Guest commands: each mints its connect ticket first, so a ticket route that answers nothing
# fails every step that runs in a guest.

guest_exec() { # <id> <user|-> <shell command>: through the owner's ingress with a minted ticket
  local id="$1" user="$2" ticket k
  shift 2
  ticket="$(mint_connect "${id}")"
  if [[ -z "${ticket}" ]]; then
    echo "no connect ticket for ${id}" >> "${report_dir}/guest.log"
    return 97
  fi
  k="$(owner_index "${id}")"
  k="${k:-0}"
  if (( tls )); then
    # The agent's wire over TLS is the CLI's: it mints its own ticket the same way.
    local -a as=()
    [[ "${user}" != - ]] && as=(--user "${user}")
    "${bin}/agentrun" --endpoint "${api_url}" --token-file "${secrets}/tenant-token" --ca-file "${certs}/ca.crt" \
      --request-timeout-secs 120 sandbox exec "${id}" "${as[@]}" -- /bin/sh -c "$*" 2>> "${report_dir}/guest.log"
    return
  fi
  local -a as=()
  [[ "${user}" != - ]] && as=(--user "${user}")
  python3 scripts/agent-exec.py --sandbox "${id}" --ingress "127.0.0.1:$(node_ingress_port "${k}")" \
    --ticket "${ticket}" --timeout "${MC_GUEST_TIMEOUT:-120}" "${as[@]}" -- /bin/sh -c "$*" 2>> "${report_dir}/guest.log"
}
guest() { # <id> <shell command>: runs it in the guest as root; its output on stdout
  local id="$1"
  shift
  guest_exec "${id}" - "$@"
}
guest_as() { # <id> <user> <shell command>
  local id="$1" user="$2"
  shift 2
  guest_exec "${id}" "${user}" "$@"
}

guest_writes() { # <id> <path> <content>: writes and reads back
  guest "$1" "printf '%s' '$3' > '$2' && sync && cat '$2'"
}

dns_lookups() { # <id> <name>: "udp=<addresses> tcp=<addresses>" as the guest resolves the name
  guest "$1" "python3 - '$2' <<'PY'
import random, socket, struct, sys
name = sys.argv[1]
try:
    udp = sorted({a[4][0] for a in socket.getaddrinfo(name, 80, socket.AF_INET)})
except OSError as error:
    udp = [type(error).__name__]
server = [l.split()[1] for l in open('/etc/resolv.conf') if l.startswith('nameserver')][0]
query_id = random.randint(0, 65535)
question = b''.join(bytes([len(p)]) + p.encode() for p in name.split('.')) + b'\\0' + struct.pack('>HH', 1, 1)
message = struct.pack('>HHHHHH', query_id, 0x0100, 1, 0, 0, 0) + question
tcp = []
try:
    family = socket.AF_INET6 if ':' in server else socket.AF_INET
    s = socket.socket(family, socket.SOCK_STREAM)
    s.settimeout(10)
    s.connect((server, 53))
    s.sendall(struct.pack('>H', len(message)) + message)
    size = struct.unpack('>H', s.recv(2))[0]
    data = b''
    while len(data) < size:
        data += s.recv(size - len(data))
    answers = struct.unpack('>H', data[6:8])[0]
    i = 12 + len(question)
    for _ in range(answers):
        i += 2 if data[i] & 0xC0 == 0xC0 else data.index(b'\\0', i) + 1 - i
        kind, _, _, length = struct.unpack('>HHIH', data[i:i + 10])
        i += 10
        if kind == 1:
            tcp.append(socket.inet_ntoa(data[i:i + length]))
        i += length
except OSError as error:
    tcp = [type(error).__name__]
print('udp=' + ','.join(udp) + ' tcp=' + ','.join(tcp))
PY"
}

# The name last asked for. Each question names a host nobody asked for before, so no cache in the
# guest or on its way can answer it: an answer went to the witness and came back.
dns_asked=""
resolves_now() { # <id>: asks a new name over both transports; the answers in ${dns_answers}
  dns_asked="q$(od -An -N8 -tx1 /dev/urandom | tr -d ' \n').dns-drill.test"
  dns_answers="$(dns_lookups "$1" "${dns_asked}")"
  [[ "${dns_answers}" == *"udp=9.9.9.53"* && "${dns_answers}" == *"tcp=9.9.9.53"* ]]
}

resolves_both() { # <label> <id>: both transports answer the witness's address
  if resolves_now "$2"; then
    acc_pass "$1: the guest resolves over UDP and TCP (${dns_answers})"
  else
    acc_fail "$1: the guest does not resolve over both transports: ${dns_answers:-nothing}"
  fi
}

witness_logged() { # <transport> <family>: the witness logged the last question over it
  python3 - "${witness_log}" "$1" "$2" "${dns_asked}" <<'PY'
import json, sys
log, transport, family, name = sys.argv[1:5]
try:
    lines = open(log).read().splitlines()
except OSError:
    sys.exit(1)
for line in lines:
    try:
        entry = json.loads(line)
    except ValueError:
        continue
    if entry.get("transport") == transport and str(entry.get("family")) == family and entry.get("name", "").rstrip(".") == name:
        sys.exit(0)
sys.exit(1)
PY
}

# ---------------------------------------------------------------------------------------------
# Sub-drills: run in the background and waited for, so a signal to this script is heard while
# they run; their verdict lines relayed as this drill's own.

sub_pid=""
run_subdrill() { # <name> <log> <command...>
  local name="$1" log="$2" status line rest failed=0
  shift 2
  "$@" > "${log}" 2>&1 &
  sub_pid=$!
  wait "${sub_pid}"
  status=$?
  sub_pid=""
  while IFS= read -r line; do
    rest="$(sed -E 's/^([0-9:]+ +)?//' <<< "${line}")"
    # A strict run's sub-drill also exits non-zero for a step it could not take.
    case "${rest}" in
      "FAIL "*) failed=1 ;;
      "UNPORTED "*) (( ACC_STRICT )) && failed=1 ;;
    esac
    acc_relay "${name}" "${rest}" || acc_note "${name}: ${rest}"
  done < <(grep -E '^([0-9:]+ +)?(PASS|FAIL|SKIP|UNPORTED|LATENCY) ' "${log}")
  if (( status != 0 && failed == 0 )); then
    acc_fail "${name}: the drill exited ${status} with no FAIL line; see ${log}"
  fi
  return 0
}

on_signal() {
  acc_fail "the run was terminated"
  [[ -n "${sub_pid}" ]] && kill -TERM "${sub_pid}" 2>/dev/null
  exit 1
}

# ---------------------------------------------------------------------------------------------
# TOML edits the library leaves to the drill: keys at a file's root, a key deleted, a table
# appended. Every table edit goes through acc_toml_set.

mc_toml_root() { # <file> <key> <toml value>: sets a key above the file's first table
  python3 - "$1" "$2" "$3" <<'PY'
import re, sys
path, key, value = sys.argv[1:4]
lines = open(path).read().split("\n")
first_table = next((i for i, l in enumerate(lines) if re.match(r"^\s*\[", l)), len(lines))
out, i, done = [], 0, False
while i < len(lines):
    line = lines[i]
    if i < first_table and re.match(rf"^\s*{re.escape(key)}\s*=", line):
        depth = line.count("[") - line.count("]")
        while depth > 0 and i + 1 < first_table:
            i += 1
            depth += lines[i].count("[") - lines[i].count("]")
        if not done:
            out.append(f"{key} = {value}")
            done = True
        i += 1
        continue
    if i == first_table and not done:
        out.append(f"{key} = {value}")
        done = True
    out.append(line)
    i += 1
if not done:
    out.append(f"{key} = {value}")
open(path, "w").write("\n".join(out))
PY
}

mc_toml_del() { # <file> <table> <key>: deletes a key (a multi-line array with it) from a table
  python3 - "$1" "$2" "$3" <<'PY'
import re, sys
path, table, key = sys.argv[1:4]
lines = open(path).read().split("\n")
out, current, i = [], "", 0
while i < len(lines):
    line = lines[i]
    m = re.match(r"^\s*\[\[?([^\]]+)\]\]?\s*$", line)
    if m:
        current = m.group(1).strip()
    if current == table and re.match(rf"^\s*{re.escape(key)}\s*=", line):
        depth = line.count("[") - line.count("]")
        while depth > 0 and i + 1 < len(lines):
            i += 1
            depth += lines[i].count("[") - lines[i].count("]")
        i += 1
        continue
    out.append(line)
    i += 1
open(path, "w").write("\n".join(out))
PY
}

mc_toml_has_table() { # <file> <table>
  grep -qE "^\[$(sed 's/\./\\./g' <<< "$2")\]\s*$" "$1"
}

mc_toml_table() { # <file> <table>: appends an empty table unless the file holds it
  mc_toml_has_table "$1" "$2" || printf '\n[%s]\n' "$2" >> "$1"
}

toml_str() { printf '"%s"' "$1"; }
toml_list() { # <items...>: a TOML array of strings
  local out="[" item sep=""
  for item in "$@"; do out+="${sep}\"${item}\""; sep=", "; done
  printf '%s]' "${out}"
}

# ---------------------------------------------------------------------------------------------
# Secrets, certificates and the files every process reads.

node_ids=()
node_uids=()
node_kids=""
proxy_kids=""
signer=""

make_secrets() {
  mkdir -p "${secrets}" "${config_dir}" "${certs}" "${work}" "${mount_dir}/metrics" "${mount_dir}/store"
  chmod 0700 "${secrets}"
  local name k
  for name in store-token store-admin-token store-collector-token store-scraper-token metrics-scraper-token \
    admin-token tenant-token tenant-local-token data-plane-service-token warm-controller-token \
    migrator-token ingress-forwarding-key; do
    acc_secret "${secrets}/${name}"
  done
  for (( k = 0; k < nodes; k++ )); do
    acc_secret "${secrets}/$(node_stem "$k")-identity-token"
    acc_secret "${secrets}/$(node_stem "$k")-control-token"
  done
  # One ticket key a signer: <kid>-seed the API server signs with, <kid>-pub a verifier lists.
  acc_ed25519 "${secrets}/ticket-1"
  acc_ed25519 "${secrets}/ticket-2"
  printf 'e2b_%s' "$(openssl rand -hex 32)" > "${secrets}/e2b-key"
  chmod 0600 "${secrets}/e2b-key"
  printf '{"Version":1,"AccessKeyId":"%s","SecretAccessKey":"%s"}' "acc${port_base}" "$(openssl rand -hex 20)" \
    > "${secrets}/s3-credentials.json"
  chmod 0600 "${secrets}/s3-credentials.json"
}

write_node_control_tokens() { # a "<node id>=<token>" line for each node, for the admin worker and the collector
  local k
  for (( k = 0; k < nodes; k++ )); do
    printf '%s=%s\n' "${node_ids[k]}" "$(cat "${secrets}/$(node_stem "$k")-control-token")"
  done > "${secrets}/node-control-tokens"
  chmod 0600 "${secrets}/node-control-tokens"
}

certificate_names() { # the names of the cell's certificates, one a line
  local k
  printf '%s\n' api-server admin
  for (( k = 0; k < nodes; k++ )); do node_stem "$k"; done
  (( tls )) || return 0
  printf '%s\n' store proxy collector drill
  for (( k = 0; k < nodes; k++ )); do printf '%s-net\n' "$(node_stem "$k")"; done
}

make_certificates() {
  # The placement channel has no cleartext form: the API server dials each node's fact listener
  # over mutual TLS and the admin worker reads the fact streams over it, so these hold an identity
  # whether or not --tls is given.
  local names
  mapfile -t names < <(certificate_names)
  scripts/tls-certs.sh "${certs}" "${names[@]}" > "${report_dir}/tls-certs.log" 2>&1 \
    || acc_die "scripts/tls-certs.sh failed: $(tail -3 "${report_dir}/tls-certs.log" | tr '\n' ' ')"
  acc_require_file "the cell's CA" "${certs}/ca.crt"
  if (( tls )); then
    ACC_CURL_ARGS=(--cacert "${certs}/ca.crt" --cert "${certs}/drill.crt" --key "${certs}/drill.key")
  fi
}

make_deny_file() {
  # The shipped file minus the documentation ranges the DNS witness lives in, and the one the warm
  # drill's egress policy and the e2b drill's inline policy name.
  grep -vxF -e '2001:db8::/32' -e '203.0.113.0/24' -e '192.0.2.0/24' \
    deploy/deny.always.example > "${config_dir}/deny.always"
  : > "${config_dir}/internal-allow.list"
  mkdir -p "${config_dir}/egress-policies"
}

make_cpu_template() { # hides RDSEED: leaf 0x7 subleaf 0, ebx bit 18 cleared
  local bitmap
  bitmap="0b$(printf 'x%.0s' $(seq 13))0$(printf 'x%.0s' $(seq 18))"
  cat > "${config_dir}/hide-rdseed.json" <<EOF
{"cpuid_modifiers": [{"leaf": "0x7", "subleaf": "0x0", "flags": 0,
  "modifiers": [{"register": "ebx", "bitmap": "${bitmap}"}]}]}
EOF
}

origin_toml="${config_dir}/origin.toml"
s3_bucket="acc-cell-${port_base}"
make_origin_config() {
  if (( s3_origin )); then
    cat > "${origin_toml}" <<EOF
kind = "s3"
id = "${origin_id}"
endpoint = "http://127.0.0.1:${s3_port}"
region = "us-east-1"
bucket = "${s3_bucket}"
prefix = "artifacts/"
addressing = "path"
credentials = { kind = "file", path = "${secrets}/s3-credentials.json" }
EOF
  else
    mkdir -p "${origin_dir}"
    cat > "${origin_toml}" <<EOF
kind = "filesystem"
id = "${origin_id}"
root = "${origin_dir}"
EOF
  fi
}

node_keys() { # <index> <kids>: the ticket keys a node verifies with, one table each
  local toml kid
  toml="$(node_toml "$1")"
  acc_toml_drop "${toml}" auth.ticket_keys
  local -a kids
  IFS=',' read -r -a kids <<< "$2"
  for kid in "${kids[@]}"; do
    printf '\n[[auth.ticket_keys]]\nkid = "%s"\npublic_key_file = "%s"\n' "${kid}" "${secrets}/${kid}-pub" >> "${toml}"
  done
}

acceptance_manifest="" # the manifest of the overlay root every node's template names
node_config() { # <index>: the node's file, from the shipped example by editing keys
  local k="$1" stem toml link run uid data
  stem="$(node_stem "$k")"
  toml="$(node_toml "$k")"
  link="$(node_link "$k")"
  run="$(node_run "$k")"
  data="${mount_dir}/${stem}/data"
  mkdir -p "${data}" "${run}"
  # The link is this cell's alone. A directory an earlier run left at its path would take the
  # link inside it and stand as the system directory itself, on a file system that runs nothing.
  if [[ -d "${link}" && ! -L "${link}" ]]; then
    rm -rf --one-file-system "${link}" || acc_die "cannot remove the directory an earlier run left at ${link}"
  fi
  ln -sfn "${data}" "${link}"
  cp deploy/agentrund.example.toml "${toml}"
  acc_node_dirs "${toml}" "${link}" ${ACC_DELTA_ROOT:+"${ACC_DELTA_ROOT}/${stem}"}
  acc_toml_set "${toml}" node run_dir "$(toml_str "${run}")"
  acc_slot_node "${toml}" "acceptance-node-$(( k + 1 ))"
  node_ids[k]="$(acc_toml_get "${toml}" node node_id "")"
  [[ -n "${node_ids[k]}" ]] || acc_die "the node file ${toml} names no node id"
  uid="${node_uids[k]:-$(acc_uuid_v7)}"
  node_uids[k]="${uid}"
  acc_toml_set "${toml}" node instance_uid "$(toml_str "${uid}")"
  acc_toml_set "${toml}" node managed true
  acc_toml_set "${toml}" node control_plane_url "$(toml_str "${api_scheme}://127.0.0.1:${api_port}")"
  acc_toml_set "${toml}" node node_token_file "$(toml_str "${secrets}/${stem}-identity-token")"
  acc_toml_set "${toml}" node fact_listen "$(toml_str "127.0.0.1:$(node_fact_port "$k")")"
  acc_toml_set "${toml}" node fact_advertise "$(toml_str "127.0.0.1:$(node_fact_port "$k")")"
  acc_toml_set "${toml}" node fact_transport '"tls"'
  acc_toml_set "${toml}" node placement_domain '"cell-1"'
  local kv
  for kv in "${placement[@]}"; do
    acc_toml_set "${toml}" node.placement "${kv%%=*}" "${kv#*=}"
  done
  acc_toml_set "${toml}" api listen "$(toml_str "127.0.0.1:$(node_api_port "$k")")"
  acc_toml_set "${toml}" api advertise "$(toml_str "127.0.0.1:$(node_api_port "$k")")"
  if (( tls )); then
    acc_toml_set "${toml}" api transport '"permissive"'
  else
    acc_toml_set "${toml}" api transport '"loopback-cleartext"'
  fi
  acc_toml_set "${toml}" tls cert_file "$(toml_str "${certs}/${stem}.crt")"
  acc_toml_set "${toml}" tls key_file "$(toml_str "${certs}/${stem}.key")"
  acc_toml_set "${toml}" tls ca_file "$(toml_str "${certs}/ca.crt")"
  acc_toml_set "${toml}" diagnostics drain_period_secs 2
  if [[ -n "${cloud_hv}" ]]; then
    acc_toml_set "${toml}" vmm backend '"cloud-hv"'
    mc_toml_table "${toml}" vmm.cloud_hv
    acc_toml_set "${toml}" vmm.cloud_hv binary "$(toml_str "${cloud_hv}")"
    acc_toml_set "${toml}" vmm.cloud_hv kernel "$(toml_str "${cloud_hv_kernel}")"
    # Every restore, fork and handoff crosses a CPU profile.
    acc_toml_set "${toml}" snapshot mode '"anon"'
    mc_toml_table "${toml}" cpu
    acc_toml_set "${toml}" cpu templates "$(toml_list "${config_dir}/hide-rdseed.json")"
  else
    acc_toml_set "${toml}" vmm.firecracker binary "$(toml_str "${firecracker}")"
    acc_toml_set "${toml}" vmm.firecracker kernel "$(toml_str "${kernel}")"
  fi
  acc_toml_set "${toml}" vmm tools_drive "$(toml_str "$(readlink -f "${ACC_TOOLS:-${tools}}")")"
  if [[ -n "${tools_envd}" ]]; then
    acc_toml_set "${toml}" vmm tools_drive_envd "$(toml_str "$(readlink -f "${tools_envd}")")"
  fi
  acc_toml_set "${toml}" artifact_storage root "$(toml_str "${mount_dir}/${stem}/artifacts")"
  acc_toml_drop "${toml}" template.artifacts
  acc_toml_set "${toml}" network deny_always_file "$(toml_str "${config_dir}/deny.always")"
  acc_toml_set "${toml}" network internal_allow_file "$(toml_str "${config_dir}/internal-allow.list")"
  # The example names a production host's disk volumes: this node measures its scratch alone.
  acc_toml_drop "${toml}" capacity.disk.volumes
  acc_toml_set "${toml}" capacity.disk node_reserve_mib 0
  acc_toml_set "${toml}" network.ingress listen "$(toml_str "127.0.0.1:$(node_ingress_port "$k")")"
  acc_toml_set "${toml}" network.ingress advertise "$(toml_str "127.0.0.1:$(node_ingress_port "$k")")"
  acc_toml_set "${toml}" network.ingress forwarded_metadata_key_file "$(toml_str "${secrets}/ingress-forwarding-key")"
  if (( tls )); then
    acc_toml_set "${toml}" network.ingress transport '"tls"'
    acc_toml_set "${toml}" network.ingress.tls cert_file "$(toml_str "${certs}/${stem}-net.crt")"
    acc_toml_set "${toml}" network.ingress.tls key_file "$(toml_str "${certs}/${stem}-net.key")"
    acc_toml_set "${toml}" network.ingress.tls ca_file "$(toml_str "${certs}/ca.crt")"
  else
    acc_toml_set "${toml}" network.ingress transport '"loopback-cleartext"'
    acc_toml_drop "${toml}" network.ingress.tls
  fi
  acc_toml_set "${toml}" network.native dns_resolver "$(toml_str "${dns_resolver}")"
  acc_toml_set "${toml}" network.native policy_directory "$(toml_str "${config_dir}/egress-policies")"
  acc_toml_set "${toml}" network.native guest_profile "$(toml_str "${guest_profile}")"
  acc_toml_set "${toml}" network.audit file "$(toml_str "${run}/net/egress-audit.jsonl")"
  acc_native_plane "${toml}" "${k}"
  # The network process's account is named before any process starts: the warm drill's
  # running-configuration check compares a process's start with its file's modification time.
  acc_net_unit_prepare "${toml}" "${k}"
  acc_toml_set "${toml}" network.probes ipv4_endpoint "$(toml_str "${probe_v4}")"
  acc_toml_set "${toml}" network.probes ipv6_endpoint "$(toml_str "${probe_v6}")"
  acc_toml_set "${toml}" auth admin_token_file "$(toml_str "${secrets}/admin-token")"
  acc_toml_set "${toml}" auth control_token_file "$(toml_str "${secrets}/${stem}-control-token")"
  # A managed node signs no ticket: the API server signs every one, the node only verifies.
  mc_toml_del "${toml}" auth ticket_seed_file
  mc_toml_del "${toml}" auth ticket_kid
  mc_toml_del "${toml}" auth ticket_keys
  acc_toml_drop "${toml}" auth.tenants
  acc_toml_set "${toml}" remote_block sparse_cache_dir "$(toml_str "${link}/sparse-chunks")"
  acc_toml_set "${toml}" remote_block.range_provider bind_addr "$(toml_str "127.0.0.1:$(( range_port_base + k ))")"
  # By mode: the origin, live mounts, hydration.
  if (( origin )); then
    acc_toml_drop "${toml}" artifact_storage.origin
    {
      printf '\n[artifact_storage.origin]\n'
      cat "${origin_toml}"
    } >> "${toml}"
  else
    acc_toml_drop "${toml}" artifact_storage.origin
  fi
  acc_toml_drop "${toml}" mounts
  if (( live_mounts )); then
    # start_s3 writes the tenant's credential in it, once the tenant has its ID.
    (umask 077 && mkdir -p "${secrets}/mount-credentials")
    cat >> "${toml}" <<EOF

[mounts]
credentials_dir = "${secrets}/mount-credentials"
allow_shared_mount_server = true

[mounts.providers.s3]
kind = "s3"
max_mounts = 4
server = "${bin}/agentrund"
endpoint = "http://127.0.0.1:${s3_port}"
region = "us-east-1"
cache_max_bytes = 268435456
EOF
  fi
  acc_toml_set "${toml}" hydration dirs "$(toml_list "${link}/hydrated" ${ACC_DELTA_ROOT:+"${ACC_DELTA_ROOT}/${stem}/hydrated"})"
  node_keys "$k" "${node_kids}"
  # Every node of the cell declares the template over the one overlay root: a sandbox restores
  # only at a node that holds its template. Last, so the overlay root joins the [remote_block]
  # table already there.
  if android_node "$k"; then
    node_boots_android "${toml}"
    return
  fi
  if [[ -z "${acceptance_manifest}" ]]; then
    acc_overlay_root "${mount_dir}/rootfs.ext4" "${mount_dir}/overlay-acceptance" "${bin}" \
      || acc_die "the template image was not encoded as an overlay root"
    acceptance_manifest="${ACC_OVERLAY_MANIFEST}"
  fi
  ACC_OVERLAY_MANIFEST="${acceptance_manifest}" acc_overlay_tables "${toml}" acceptance \
    || acc_die "${toml} does not declare the template acceptance"
  acc_toml_valid "${toml}" || acc_die "${toml} does not parse"
}

android_node() { (( android && $1 == 1 )); } # <index>: whether the node's guests run Android
node_boots_android() { # <node file>: the runtime, the kernel and the template of a node of Android guests
  local toml="$1"
  acc_toml_set "${toml}" vmm.firecracker kernel "$(toml_str "${android_kernel}")"
  # The drill registers these same objects for its tenant.
  acc_android_root "${android_oci}" "${mount_dir}/android-node" "${bin}" \
    || acc_die "the Android image did not become an overlay root"
  cat >> "${toml}" <<EOF

[vmm.firecracker.runtime.platform]
os = "android"
architecture = "x86_64"

[vmm.firecracker.runtime.boot]
kind = "linux_kernel"
EOF
  acc_overlay_tables "${toml}" android-node || acc_die "${toml} does not declare its Android template"
  acc_toml_valid "${toml}" || acc_die "${toml} does not parse"
}

check_node_config() { # <index>
  local toml
  toml="$(node_toml "$1")"
  "${bin}/agentrund" --config "${toml}" --check > "${report_dir}/check-$(node_stem "$1").log" 2>&1 \
    || acc_die "agentrund refuses the configuration: $(tail -2 "${report_dir}/check-$(node_stem "$1").log" | tr '\n' ' ')"
}

memtotal_mib="$(awk '/^MemTotal:/ { print int($2 / 1024) }' /proc/meminfo)"

write_api_config() { # <file> <port> <replica id> <boot snapshot file>
  local f="$1" port="$2" replica="$3" boot="$4" k quota_mode=off quota_limit=0 degrade=fail_closed
  local running=16
  # The limit is judged by what the nodes reported last, so a burst that kills as it creates needs
  # room above what it holds at once.
  (( burst )) && running=128
  cp deploy/api-server.example.toml "${f}"
  acc_api_network "${f}"
  acc_toml_set "${f}" api listen "$(toml_str "127.0.0.1:${port}")"
  if (( tls )); then
    acc_toml_set "${f}" api transport '"permissive"'
  else
    acc_toml_set "${f}" api transport '"loopback-cleartext"'
    # The shipped file asks a platform caller for a certificate, which no cleartext call has.
    acc_toml_set "${f}" api platform_certificates '"optional"'
  fi
  acc_toml_set "${f}" tls certificate_file "$(toml_str "${certs}/api-server.crt")"
  acc_toml_set "${f}" tls key_file "$(toml_str "${certs}/api-server.key")"
  acc_toml_set "${f}" tls ca_file "$(toml_str "${certs}/ca.crt")"
  acc_toml_set "${f}" api_server replica_id "$(toml_str "${replica}")"
  acc_toml_set "${f}" api_server public_endpoint "$(toml_str "${api_url}")"
  acc_toml_set "${f}" api_server ingress_endpoint "$(toml_str "${proxy_url}")"
  acc_toml_set "${f}" api_server default_vcpus "${default_vcpus}"
  acc_toml_set "${f}" api_server default_mem_mib "${default_mem_mib}"
  acc_toml_set "${f}" api_server boot_snapshot_file "$(toml_str "${boot}")"
  # Long enough that a ticket minted before the rotation is still current when the node drops
  # its key, so the refusal is the key's and not expiry's.
  acc_toml_set "${f}" api_server ticket_ttl_secs 1800
  (( replicas_drill )) && acc_toml_set "${f}" api_server boot_snapshot_interval_secs 2
  acc_toml_set "${f}" placement domain '"cell-1"'
  acc_toml_set "${f}" store url "$(toml_str "${store_url}")"
  acc_toml_set "${f}" store token_file "$(toml_str "${secrets}/store-token")"
  if (( redis )); then
    acc_toml_set "${f}" redis url "$(toml_str "redis://127.0.0.1:${redis_port}")"
    acc_toml_set "${f}" redis key_prefix "$(toml_str "${redis_prefix}")"
  else
    acc_toml_drop "${f}" redis
  fi
  acc_toml_set "${f}" ticket signing_key_id "$(toml_str "${signer}")"
  acc_toml_set "${f}" ticket signing_seed_file "$(toml_str "${secrets}/${signer}-seed")"
  acc_toml_set "${f}" data_plane token_file "$(toml_str "${secrets}/data-plane-service-token")"
  acc_toml_set "${f}" warm_controller token_file "$(toml_str "${secrets}/warm-controller-token")"
  acc_toml_set "${f}" metrics_scraper token_file "$(toml_str "${secrets}/metrics-scraper-token")"
  acc_toml_set "${f}" metrics exit_file "$(toml_str "${mount_dir}/metrics/${replica}.prom")"
  acc_toml_drop "${f}" operator
  acc_toml_set "${f}" migration token_file "$(toml_str "${secrets}/migrator-token")"
  if (( migration )); then
    # The shipped bounds, but a stop that ends within a minute for the failed hold.
    acc_toml_set "${f}" migration stop_timeout_secs 20
    [[ -n "${ACC_MIGRATION_ROUNDS:-}" ]] && acc_toml_set "${f}" migration rounds "${ACC_MIGRATION_ROUNDS}"
  fi
  if (( e2b )); then
    mc_toml_table "${f}" e2b
    acc_toml_set "${f}" e2b path_prefix "$(toml_str "${e2b_prefix}")"
    acc_toml_set "${f}" e2b sdk_domain "$(toml_str "${e2b_domain}")"
  else
    acc_toml_drop "${f}" e2b
  fi
  if (( replicas_drill )); then
    quota_mode=approx; quota_limit=12; degrade=local_rate_limit
  elif (( warm )); then
    quota_mode=approx; quota_limit=12
  fi
  acc_toml_drop "${f}" tenants
  acc_toml_drop "${f}" nodes
  {
    printf '\n[[tenants]]\nname = "%s"\nauth_epoch = 1\nrevoked = false\ntoken_file = "%s"\n' \
      "${tenant}" "${secrets}/tenant-token"
    printf 'quota_mode = "%s"\nquota_limit = %s\nquota_margin = 0\nredis_degrade = "%s"\n' \
      "${quota_mode}" "${quota_limit}" "${degrade}"
    printf 'local_bucket_capacity = 10\nlocal_refill_per_second = 1.0\narchive_target = "object_storage"\n'
    printf 'scheduling_weight = 1\nmax_queued_operations = 64\nmax_admitted_operations = 16\nmax_running_sandboxes = %s\n' "${running}"
    # A shape no node can host.
    (( warm )) && printf 'sandbox_mem_mib_max = %s\n' $(( 32 * memtotal_mib ))
    (( host_loss )) && printf 'replica_period_secs = 30\n'
    # Small numbers, so that the drill meets them.
    (( disk_versions )) && printf 'data_disk_gib_max = 8\ndisk_version_keep_last_count = 30\ndurable_disk_version_max = 3\n'
    (( e2b )) && printf 'e2b_key_file = "%s"\narchive_after_secs = 600\n' "${secrets}/e2b-key"
    if (( paused_relief )); then
      printf '\n[[tenants]]\nname = "%s"\nauth_epoch = 1\nrevoked = false\ntoken_file = "%s"\n' \
        "${local_tenant}" "${secrets}/tenant-local-token"
      printf 'archive_target = "none"\nmax_running_sandboxes = 16\n'
    fi
    for (( k = 0; k < nodes; k++ )); do
      printf '\n[[nodes]]\nnode_id = "%s"\ninstance_uid = "%s"\nidentity_token_file = "%s"\ncontrol_token_file = "%s"\n' \
        "${node_ids[k]}" "${node_uids[k]}" "${secrets}/$(node_stem "$k")-identity-token" \
        "${secrets}/$(node_stem "$k")-control-token"
    done
  } >> "${f}"
  acc_toml_valid "${f}" || acc_die "${f} does not parse"
  "${bin}/agentrun-api-server" --config "${f}" --check > "${report_dir}/check-api-server.log" 2>&1 \
    || acc_die "agentrun-api-server refuses ${f}: $(tail -2 "${report_dir}/check-api-server.log" | tr '\n' ' ')"
}

write_proxy_config() { # <kids>
  local f="${config_dir}/ingress.toml" kids keys="" sep="" kid endpoints
  cp deploy/ingress.example.toml "${f}"
  mc_toml_root "${f}" listen "$(toml_str "127.0.0.1:${proxy_port}")"
  mc_toml_root "${f}" public_scheme '"http"'
  mc_toml_root "${f}" trusted_proxy_cidrs '[]'
  mc_toml_root "${f}" metadata_key_file "$(toml_str "${secrets}/ingress-forwarding-key")"
  IFS=',' read -r -a kids <<< "$1"
  for kid in "${kids[@]}"; do
    keys+="${sep}{ kid = \"${kid}\", public_key = \"$(tr -d '\n' < "${secrets}/${kid}-pub")\" }"
    sep=", "
  done
  mc_toml_root "${f}" ticket_keys "[${keys}]"
  (( e2b )) && mc_toml_root "${f}" sdk_domain "$(toml_str "${e2b_domain}")"
  endpoints="$(toml_list "${api_url}" $( (( api_replicas )) && echo "${api2_url}"))"
  acc_toml_set "${f}" control_plane endpoints "${endpoints}"
  acc_toml_set "${f}" control_plane service_token_file "$(toml_str "${secrets}/data-plane-service-token")"
  acc_toml_set "${f}" control_plane node_table_file "$(toml_str "${mount_dir}/run/ingress-node-table.json")"
  acc_toml_set "${f}" metrics exit_file "$(toml_str "${mount_dir}/metrics/agentrun-ingress.prom")"
  mkdir -p "${mount_dir}/run"
  if (( tls )); then
    acc_toml_set "${f}" tls certificate "$(toml_str "${certs}/proxy.crt")"
    acc_toml_set "${f}" tls key "$(toml_str "${certs}/proxy.key")"
    acc_toml_set "${f}" tls ca "$(toml_str "${certs}/ca.crt")"
  else
    acc_toml_drop "${f}" tls
  fi
  acc_toml_valid "${f}" || acc_die "${f} does not parse"
  "${bin}/agentrun-ingress" --config "${f}" --check > "${report_dir}/check-ingress.log" 2>&1 \
    || acc_die "agentrun-ingress refuses ${f}: $(tail -2 "${report_dir}/check-ingress.log" | tr '\n' ' ')"
}

collector_lease_secs=10
write_collector_config() { # <mode>
  local f="${config_dir}/collector.toml"
  cp deploy/collector.example.toml "${f}"
  mc_toml_root "${f}" store_url "$(toml_str "${store_url}")"
  mc_toml_root "${f}" store_token_file "$(toml_str "${secrets}/store-collector-token")"
  write_node_control_tokens
  mc_toml_root "${f}" node_control_token_file "$(toml_str "${secrets}/node-control-tokens")"
  acc_toml_set "${f}" collector mode "$(toml_str "$1")"
  # The age is a backstop: this run proves what decides without it.
  acc_toml_set "${f}" collector min_object_age_secs 0
  acc_toml_set "${f}" collector lease_ttl_secs "${collector_lease_secs}"
  acc_toml_set "${f}" collector call_timeout_secs 5
  acc_toml_set "${f}" metrics listen "$(toml_str "127.0.0.1:$(( range_port_base + 10 ))")"
  if (( tls )); then
    acc_toml_set "${f}" tls certificate "$(toml_str "${certs}/collector.crt")"
    acc_toml_set "${f}" tls key "$(toml_str "${certs}/collector.key")"
    acc_toml_set "${f}" tls ca "$(toml_str "${certs}/ca.crt")"
  else
    acc_toml_drop "${f}" tls
  fi
  acc_toml_set "${f}" origin kind '"filesystem"'
  acc_toml_set "${f}" origin id "$(toml_str "${origin_id}")"
  acc_toml_set "${f}" origin root "$(toml_str "${origin_dir}")"
  acc_toml_valid "${f}" || acc_die "${f} does not parse"
  "${bin}/agentrun-collector" --config "${f}" --check > "${report_dir}/check-collector.log" 2>&1 \
    || acc_die "agentrun-collector refuses ${f}: $(tail -2 "${report_dir}/check-collector.log" | tr '\n' ' ')"
}

configure() { # <signer> <node kids> <proxy kids>: every file that names a ticket key, regenerated
  signer="$1"
  node_kids="$2"
  proxy_kids="$3"
  write_api_config "${config_dir}/api-server.toml" "${api_port}" agentrun-api-server-1 "${mount_dir}/api-boot.json"
  if (( api_replicas )); then
    write_api_config "${config_dir}/api-server-2.toml" "${api2_port}" agentrun-api-server-2 "${mount_dir}/api-boot-2.json"
  fi
  local k
  for (( k = 0; k < nodes; k++ )); do
    [[ -f "$(node_toml "$k")" ]] && node_keys "$k" "${node_kids}"
  done
  write_proxy_config "${proxy_kids}"
}

# ---------------------------------------------------------------------------------------------
# Starting and stopping the cell's processes.

start_redis() {
  acc_start redis "${report_dir}/redis.log" redis-server --port "${redis_port}" --bind 127.0.0.1 \
    --save "" --appendonly no
  acc_wait_port "${redis_port}" redis 30 || acc_die "redis did not listen: $(tail -3 "${report_dir}/redis.log" | tr '\n' ' ')"
}
stop_redis() { acc_stop redis; }

store_exit_file() { echo "${mount_dir}/metrics/agentrun-store-$1.prom"; } # <port>
store_args() { # <port>
  local -a args=(--listen "127.0.0.1:$1"
    --api-server-token-file "${secrets}/store-token"
    --admin-worker-token-file "${secrets}/store-admin-token"
    --collector-token-file "${secrets}/store-collector-token"
    --scraper-token-file "${secrets}/store-scraper-token"
    --metrics-exit-file "$(store_exit_file "$1")")
  if (( tls )); then
    args+=(--transport tls --tls-cert "${certs}/store.crt" --tls-key "${certs}/store.key" --tls-ca "${certs}/ca.crt")
  fi
  if [[ -n "${store_postgres}" ]]; then
    args+=(--backend postgres --postgres-url-file "${store_postgres}"
      --postgres-transport loopback-cleartext --postgres-schema "${store_schema}")
    if (( store_replicas )); then args+=(--replicas 2); else args+=(--replicas 1); fi
  else
    args+=(--backend sqlite --sqlite-path "${mount_dir}/store/store.sqlite")
  fi
  printf '%s\n' "${args[@]}"
}

write_tcp_proxy() {
  cat > "${work}/tcp_proxy.py" <<'PY'
"""A TCP proxy in front of the store's replicas: connections go to them in turn, and past one that
does not accept."""
import itertools, socket, sys, threading

listen, upstreams = int(sys.argv[1]), [int(p) for p in sys.argv[2:]]
turns = itertools.count()


def pump(a, b):
    try:
        while True:
            data = a.recv(65536)
            if not data:
                break
            b.sendall(data)
    except OSError:
        pass
    finally:
        for s in (a, b):
            try:
                s.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass


def serve(client):
    first = next(turns) % len(upstreams)
    for port in upstreams[first:] + upstreams[:first]:
        try:
            upstream = socket.create_connection(("127.0.0.1", port), timeout=2)
            upstream.settimeout(None)
            break
        except OSError:
            continue
    else:
        client.close()
        return
    threading.Thread(target=pump, args=(client, upstream), daemon=True).start()
    pump(upstream, client)


server = socket.socket()
server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
server.bind(("127.0.0.1", listen))
server.listen(256)
while True:
    conn, _ = server.accept()
    threading.Thread(target=serve, args=(conn,), daemon=True).start()
PY
}

start_store() {
  local -a args
  if (( store_replicas )); then
    mapfile -t args < <(store_args "${store_a_port}")
    "${bin}/agentrun-store" "${args[@]}" --check > "${report_dir}/check-store.log" 2>&1 \
      || acc_die "agentrun-store refuses its flags: $(tail -2 "${report_dir}/check-store.log" | tr '\n' ' ')"
    acc_start store-a "${report_dir}/store-a.log" env RUST_LOG=agentrun=info,warn "${bin}/agentrun-store" "${args[@]}"
    mapfile -t args < <(store_args "${store_b_port}")
    acc_start store-b "${report_dir}/store-b.log" env RUST_LOG=agentrun=info,warn "${bin}/agentrun-store" "${args[@]}"
    write_tcp_proxy
    acc_start store-proxy "${report_dir}/store-proxy.log" python3 "${work}/tcp_proxy.py" "${store_port}" \
      "${store_a_port}" "${store_b_port}"
    acc_wait_port "${store_a_port}" store-a 120 || acc_die "store-a did not listen: $(tail -3 "${report_dir}/store-a.log" | tr '\n' ' ')"
    acc_wait_port "${store_b_port}" store-b 120 || acc_die "store-b did not listen: $(tail -3 "${report_dir}/store-b.log" | tr '\n' ' ')"
  else
    mapfile -t args < <(store_args "${store_port}")
    "${bin}/agentrun-store" "${args[@]}" --check > "${report_dir}/check-store.log" 2>&1 \
      || acc_die "agentrun-store refuses its flags: $(tail -2 "${report_dir}/check-store.log" | tr '\n' ' ')"
    acc_start store "${report_dir}/store.log" env RUST_LOG=agentrun=info,warn "${bin}/agentrun-store" "${args[@]}"
  fi
  acc_wait_port "${store_port}" "$( (( store_replicas )) && echo store-proxy || echo store)" 120 \
    || acc_die "the store did not listen"
  mc_until 60 store_healthy || acc_die "the store does not answer /healthz"
  (( tls )) || return 0
  # Its callers' tokens cross this hop: it takes a caller that shows a certificate of the cell, and
  # nothing else.
  if curl -sS -o /dev/null --max-time 5 --cacert "${certs}/ca.crt" "${store_url}/healthz" 2>> "${report_dir}/curl.log"; then
    acc_fail "agentrun-store over mutual TLS: it answers a caller without a certificate"
  elif curl -sS -o /dev/null --max-time 5 "http://127.0.0.1:${store_port}/healthz" 2>> "${report_dir}/curl.log"; then
    acc_fail "agentrun-store over mutual TLS: it answers in cleartext"
  else
    acc_pass "agentrun-store over mutual TLS"
  fi
}
store_healthy() { [[ "$(mc_http "${work}/healthz.json" GET "${store_url}/healthz" -)" == 200 ]]; }
stop_store() {
  if (( store_replicas )); then
    acc_stop_checked store-proxy
    acc_stop_checked store-a
    acc_stop_checked store-b
  else
    acc_stop_checked store
  fi
}

api_log() { if [[ "${1:-1}" == 2 ]]; then echo "${report_dir}/api-server-2.log"; else echo "${report_dir}/api-server.log"; fi; }
# An API server is ready once one live node is admitted: the cell's first start waits for it to
# listen (listen), and for it to be ready after its first node runs (api_ready).
start_api() { # [replica 1|2] [listen]
  local replica="${1:-1}" name=api-server f="${config_dir}/api-server.toml" port="${api_port}"
  if [[ "${replica}" == 2 ]]; then name=api-server-2; f="${config_dir}/api-server-2.toml"; port="${api2_port}"; fi
  acc_start "${name}" "$(api_log "${replica}")" env RUST_LOG=agentrun=info,agentrun_cp_api::migration=debug,warn \
    "${bin}/agentrun-api-server" --config "${f}"
  acc_wait_port "${port}" "${name}" 120 || acc_die "${name} did not listen: $(tail -3 "$(api_log "${replica}")" | tr '\n' ' ')"
  [[ "${2:-}" == listen ]] || api_ready "${replica}"
}
api_ready() { # [replica 1|2]
  local replica="${1:-1}" name=api-server port="${api_port}"
  if [[ "${replica}" == 2 ]]; then name=api-server-2; port="${api2_port}"; fi
  acc_wait_ready "${port}" "${name}" 120 || acc_die "${name} is not ready: $(tail -3 "$(api_log "${replica}")" | tr '\n' ' ')"
}
stop_api() { # [replica]
  if [[ "${1:-1}" == 2 ]]; then acc_stop_checked api-server-2; else acc_stop_checked api-server; fi
}

admin_args=()
warm_quota_reconcile_secs=3600
start_admin() {
  admin_args=(--worker-id admin-1 --cell-id cell-1 --store-url "${store_url}" --interval-secs 5
    --metrics-exit-file "${mount_dir}/metrics/agentrun-admin.prom" --api-server-url "${api_url}"
    --metrics-listen "127.0.0.1:${admin_metrics_port}"
    --tls-cert "${certs}/admin.crt" --tls-key "${certs}/admin.key" --tls-ca "${certs}/ca.crt")
  (( api_replicas )) && admin_args+=(--api-server-url "${api2_url}")
  if (( warm )); then
    # Held off while the warm drill runs, so the counter it reads moves only with its creates.
    admin_args+=(--redis-url "redis://127.0.0.1:${redis_port}" --redis-key-prefix "${redis_prefix}"
      --warm-interval-secs 15 --quota-reconcile-interval-secs "${warm_quota_reconcile_secs}")
  elif (( replicas_drill )); then
    admin_args+=(--redis-url "redis://127.0.0.1:${redis_port}" --redis-key-prefix "${redis_prefix}"
      --quota-reconcile-interval-secs 3)
  elif (( e2b )); then
    admin_args+=(--redis-url "redis://127.0.0.1:${redis_port}" --redis-key-prefix "${redis_prefix}")
  fi
  write_node_control_tokens
  admin_args+=(--store-token-file "${secrets}/store-admin-token"
    --node-control-token-file "${secrets}/node-control-tokens"
    --warm-controller-token-file "${secrets}/warm-controller-token"
    --migrator-token-file "${secrets}/migrator-token")
  "${bin}/agentrun-admin" "${admin_args[@]}" --check=full > "${report_dir}/check-admin.log" 2>&1 \
    || acc_die "agentrun-admin refuses its settings: $(tail -2 "${report_dir}/check-admin.log" | tr '\n' ' ')"
  acc_start admin "${report_dir}/admin.log" env RUST_LOG=agentrun=info,warn \
    "${bin}/agentrun-admin" "${admin_args[@]}"
  acc_wait_port "${admin_metrics_port}" admin 60 || acc_die "agentrun-admin did not listen: $(tail -3 "${report_dir}/admin.log" | tr '\n' ' ')"
}
stop_admin() { acc_stop_checked admin; }

node_env() { # <index>: the environment of the node's processes
  local -a envs=()
  (( toolkits )) && envs+=(SSL_CERT_FILE="${work}/ca-bundle.pem")
  # Nothing at all when it is empty: printf with no argument still prints its newline.
  if (( ${#envs[@]} > 0 )); then printf '%s\n' "${envs[@]}"; fi
}

start_remote() { # <index>
  local k="$1" stem
  stem="$(node_stem "$k")"
  acc_start_remote "${stem}" "$(remote_log "$k")" "${bin}/agentrund" "$(node_toml "$k")" "$k"
  acc_wait_remote "$(node_run "$k")" "${stem}-remote" 120 \
    || acc_die "${stem}'s remote process is not serving: $(tail -3 "$(remote_log "$k")" | tr '\n' ' ')"
}
start_net() { # <index>
  local k="$1" stem
  stem="$(node_stem "$k")"
  if [[ "${ACC_NET_UNIT:-0}" == 1 ]]; then
    acc_start_net_unit "${stem}" "$(net_log "$k")" "${bin}/agentrund" "$(node_toml "$k")" "$k"
  else
    acc_start_net "${stem}" "$(net_log "$k")" "${bin}/agentrund" "$(node_toml "$k")" "$k"
  fi
  acc_wait_net "$(node_run "$k")" "${stem}-net" 60 \
    || acc_die "${stem}'s network process did not bind: $(tail -3 "$(net_log "$k")" | tr '\n' ' ')"
}
stop_net() { # <index>
  local stem
  stem="$(node_stem "$1")"
  if [[ "${ACC_NET_UNIT:-0}" == 1 ]]; then acc_stop_net_unit "${stem}-net"; else acc_stop_checked "${stem}-net"; fi
}
start_control() { # <index> [agentrund]
  local k="$1" agentrund="${2:-${bin}/agentrund}" stem
  stem="$(node_stem "$k")"
  local -a envs
  mapfile -t envs < <(node_env "$k")
  acc_start_node "${stem}" "$(node_log "$k")" env RUST_LOG="${ACC_NODE_RUST_LOG:-agentrun=info,warn}" \
    "${envs[@]}" "${agentrund}" --config "$(node_toml "$k")"
  acc_wait_port "$(node_api_port "$k")" "${stem}" 240 \
    || acc_die "${stem} did not listen: $(tail -3 "$(node_log "$k")" | tr '\n' ' ')"
  acc_wait_ready "$(node_api_port "$k")" "${stem}" 240 \
    || acc_die "${stem} is not ready: $(tail -3 "$(node_log "$k")" | tr '\n' ' ')"
}
stop_control() { acc_stop_checked "$(node_stem "$1")"; }
start_node() { # <index>: remote, network, control: a node is three processes
  start_remote "$1"
  start_net "$1"
  start_control "$1"
}

start_proxy() {
  acc_start proxy "${report_dir}/proxy.log" env RUST_LOG=agentrun=info,warn "${bin}/agentrun-ingress" \
    --config "${config_dir}/ingress.toml" --metrics-listen "127.0.0.1:${proxy_metrics_port}"
  acc_wait_port "${proxy_port}" proxy 60 || acc_die "agentrun-ingress did not listen: $(tail -3 "${report_dir}/proxy.log" | tr '\n' ' ')"
}
stop_proxy() { acc_stop_checked proxy; }

# ---------------------------------------------------------------------------------------------
# The S3 store, the toolkit source server and the DNS witness.

s3_container="ar-cell-s3-${port_base}"
s3_started=0
start_s3() {
  local image="${CELL_S3_IMAGE:-}" env_file="${secrets}/s3-store.env" secret
  secret="$(jv "${secrets}/s3-credentials.json" SecretAccessKey)"
  # The store is the image named, else one this host already holds, so a cell needs no pull.
  if [[ -z "${image}" ]]; then
    for image in minio/minio rustfs/rustfs:latest; do
      docker image inspect "${image}" > /dev/null 2>&1 && break
    done
  fi
  docker rm -f "${s3_container}" > /dev/null 2>&1
  local -a store=(docker run -d --name "${s3_container}" -p "127.0.0.1:${s3_port}:9000" --env-file "${env_file}")
  case "${image}" in
    *rustfs*)
      (umask 077 && printf 'RUSTFS_ACCESS_KEY=%s\nRUSTFS_SECRET_KEY=%s\nRUSTFS_VOLUMES=/data\nRUSTFS_ADDRESS=0.0.0.0:9000\n' \
        "acc${port_base}" "${secret}" > "${env_file}")
      store+=(--user 0:0 "${image}") ;;
    *)
      (umask 077 && printf 'MINIO_ROOT_USER=%s\nMINIO_ROOT_PASSWORD=%s\n' "acc${port_base}" "${secret}" > "${env_file}")
      store+=("${image}" server /data) ;;
  esac
  "${store[@]}" > "${report_dir}/s3-start.log" 2>&1 \
    || acc_die "the S3 store ${image} did not start: $(tail -3 "${report_dir}/s3-start.log" | tr '\n' ' ')"
  s3_started=1
  acc_s3_bucket "http://127.0.0.1:${s3_port}" "${s3_bucket}" "acc${port_base}" \
    "$(jv "${secrets}/s3-credentials.json" SecretAccessKey)" us-east-1 \
    || acc_die "the S3 store made no bucket ${s3_bucket}"
  if (( live_mounts )); then
    acc_s3_bucket "http://127.0.0.1:${s3_port}" livemount "acc${port_base}" \
      "$(jv "${secrets}/s3-credentials.json" SecretAccessKey)" us-east-1 \
      || acc_die "the S3 store made no bucket livemount"
    # The node reads <directory>/<tenant>/<secret_ref>, and refuses what others may read.
    (umask 077
      mkdir -p "${secrets}/mount-credentials/${tenant_id}"
      printf 'access_key_id=acc%s\nsecret_access_key=%s\n' "${port_base}" \
        "$(jv "${secrets}/s3-credentials.json" SecretAccessKey)" \
        > "${secrets}/mount-credentials/${tenant_id}/livemount")
  fi
}
stop_s3() {
  (( s3_started )) || return 0
  docker logs "${s3_container}" > "${report_dir}/s3.log" 2>&1
  docker rm -f "${s3_container}" > /dev/null 2>&1
}

witness_slot="${ACC_SLOT:-0}"
witness_ns="mcdns${witness_slot}"
witness_host_link="mcdns${witness_slot}h"
witness_v6="2001:db8:5d:${witness_slot}::2"
witness_silent="2001:db8:5d:${witness_slot}::3"
witness_silent_too="2001:db8:5d:${witness_slot}::4"
witness_v4="203.0.113.$(( 4 * witness_slot + 2 ))"
witness_v4_host="203.0.113.$(( 4 * witness_slot + 1 ))"
witness_port=5353
witness_answer="9.9.9.53"
witness_allowed_port=7007
witness_denied_port=7008
witness_log="${report_dir}/dns-witness.jsonl"
witness_made=0

write_witness() {
  cat > "${work}/dns_witness.py" <<'PY'
"""The DNS witness: answers every A query with one address over UDP and TCP, logs each query;
silent addresses that answer nothing; TCP loggers that log every line, and how the connection ended."""
import json, socket, struct, sys, threading, time

v6, v4, silent, silent_too, port, answer, log, allowed, denied, lines_log = sys.argv[1:11]
port, allowed, denied = int(port), int(allowed), int(denied)
out = open(log, "a", buffering=1)
lines = open(lines_log, "a", buffering=1)
lock = threading.Lock()


def reply(query):
    qid, flags, qd = struct.unpack(">HHH", query[:6])
    i, labels = 12, []
    while query[i]:
        labels.append(query[i + 1:i + 1 + query[i]].decode(errors="replace"))
        i += query[i] + 1
    kind = struct.unpack(">H", query[i + 1:i + 3])[0]
    question = query[12:i + 5]
    name = ".".join(labels)
    body = b""
    count = 0
    if kind == 1:
        body = b"\xc0\x0c" + struct.pack(">HHIH", 1, 1, 30, 4) + socket.inet_aton(answer)
        count = 1
    return name, struct.pack(">HHHHHH", qid, 0x8180, 1, count, 0, 0) + question + body


def note(transport, name, family):
    with lock:
        out.write(json.dumps({"transport": transport, "name": name, "family": family, "at": time.time()}) + "\n")


def udp(address, family):
    s = socket.socket(socket.AF_INET6 if family == 6 else socket.AF_INET, socket.SOCK_DGRAM)
    s.bind((address, port))
    while True:
        data, peer = s.recvfrom(4096)
        try:
            name, response = reply(data)
        except Exception:
            continue
        note("udp", name, family)
        s.sendto(response, peer)


def tcp_client(conn, family):
    try:
        size = struct.unpack(">H", conn.recv(2))[0]
        data = b""
        while len(data) < size:
            data += conn.recv(size - len(data))
        name, response = reply(data)
        note("tcp", name, family)
        conn.sendall(struct.pack(">H", len(response)) + response)
    except Exception:
        pass
    finally:
        conn.close()


def tcp(address, family, handler=tcp_client, listen_port=port):
    s = socket.socket(socket.AF_INET6 if family == 6 else socket.AF_INET, socket.SOCK_STREAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind((address, listen_port))
    s.listen(64)
    while True:
        conn, _ = s.accept()
        threading.Thread(target=handler, args=(conn, family), daemon=True).start()


def silent_udp(address):
    s = socket.socket(socket.AF_INET6, socket.SOCK_DGRAM)
    s.bind((address, port))
    while True:
        s.recvfrom(4096)


def logger(listen_port):
    # Each line is logged as it arrives, and the connection is held until its peer ends it, so a
    # guest can keep one open; its end is logged too (`end`: how it ended), which tells a
    # connection the network went silent on from one that was closed.
    def handle(conn, family):
        data, how = b"", "closed"
        try:
            peer = "%s:%d" % conn.getpeername()[:2]
        except OSError:
            peer = ""
        try:
            while True:
                chunk = conn.recv(4096)
                if not chunk:
                    break
                data += chunk
                *complete, data = data.split(b"\n")
                with lock:
                    for line in complete:
                        lines.write(json.dumps({"port": listen_port, "peer": peer, "line": line.decode(errors="replace").rstrip("\r"), "family": family, "at": time.time()}) + "\n")
        except OSError as error:
            how = type(error).__name__
        finally:
            with lock:
                if data:
                    lines.write(json.dumps({"port": listen_port, "peer": peer, "line": data.decode(errors="replace"), "family": family, "at": time.time()}) + "\n")
                lines.write(json.dumps({"port": listen_port, "peer": peer, "end": how, "family": family, "at": time.time()}) + "\n")
            conn.close()
    return handle


threads = [
    (udp, (v6, 6)), (udp, (v4, 4)), (tcp, (v6, 6)), (tcp, (v4, 4)), (silent_udp, (silent,)),
    (silent_udp, (silent_too,)),
    (tcp, (silent, 6, lambda c, f: None)), (tcp, (silent_too, 6, lambda c, f: None)),
]
for listen_port in (allowed, denied):
    threads.append((tcp, (v6, 6, logger(listen_port), listen_port)))
    threads.append((tcp, (v4, 4, logger(listen_port), listen_port)))
for target, args in threads:
    threading.Thread(target=target, args=args, daemon=True).start()
print("witness ready", flush=True)
while True:
    time.sleep(3600)
PY
}

start_witness() {
  # A free plane does not prove ownership: a namespace or link already there is someone else's.
  if ip netns list 2>/dev/null | awk '{ print $1 }' | grep -qx "${witness_ns}"; then
    acc_die "the DNS witness's namespace ${witness_ns} already exists"
  fi
  ip link show "${witness_host_link}" > /dev/null 2>&1 && acc_die "the DNS witness's link ${witness_host_link} already exists"
  witness_made=1
  ip netns add "${witness_ns}" || acc_die "cannot make the namespace ${witness_ns}"
  ip link add "${witness_host_link}" type veth peer name mcdnsp netns "${witness_ns}" \
    || acc_die "cannot make the witness's link"
  ip addr add "2001:db8:5d:${witness_slot}::1/64" dev "${witness_host_link}" nodad
  ip addr add "${witness_v4_host}/30" dev "${witness_host_link}"
  ip link set "${witness_host_link}" up
  ip -n "${witness_ns}" link set lo up
  ip -n "${witness_ns}" addr add "${witness_v6}/64" dev mcdnsp nodad
  ip -n "${witness_ns}" addr add "${witness_silent}/64" dev mcdnsp nodad
  ip -n "${witness_ns}" addr add "${witness_silent_too}/64" dev mcdnsp nodad
  ip -n "${witness_ns}" addr add "${witness_v4}/30" dev mcdnsp
  ip -n "${witness_ns}" link set mcdnsp up
  ip -n "${witness_ns}" -6 route add default via "2001:db8:5d:${witness_slot}::1" dev mcdnsp
  ip -n "${witness_ns}" route add default via "${witness_v4_host}" dev mcdnsp
  write_witness
  : > "${witness_log}"
  : > "${report_dir}/dns-witness-lines.jsonl"
  acc_start dns-witness "${report_dir}/dns-witness.log" ip netns exec "${witness_ns}" python3 "${work}/dns_witness.py" \
    "${witness_v6}" "${witness_v4}" "${witness_silent}" "${witness_silent_too}" "${witness_port}" "${witness_answer}" "${witness_log}" \
    "${witness_allowed_port}" "${witness_denied_port}" "${report_dir}/dns-witness-lines.jsonl"
  mc_until 10 grep -q 'witness ready' "${report_dir}/dns-witness.log" || acc_die "the DNS witness did not start"
}

stop_witness() {
  (( witness_made )) || return 0
  acc_stop dns-witness
  ip link del "${witness_host_link}" 2>/dev/null
  ip netns del "${witness_ns}" 2>/dev/null
  witness_made=0
}

toolkit_server_started=0
host_v4=""
write_toolkit_server() {
  cat > "${work}/toolkit_server.py" <<'PY'
"""The toolkit sources: an HTTPS file server over one directory."""
import functools, http.server, ssl, sys

address, port, directory, cert, key = sys.argv[1:6]
handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=directory)
server = http.server.ThreadingHTTPServer((address, int(port)), handler)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(cert, key)
server.socket = context.wrap_socket(server.socket, server_side=True)
print("serving", flush=True)
server.serve_forever()
PY
}

make_toolkit_sources() { # the files a toolkit is published from
  local dir="${mount_dir}/toolkit-sources" tree i
  rm -rf "${dir}"
  mkdir -p "${dir}"
  tree="${work}/harness"
  rm -rf "${tree}"
  mkdir -p "${tree}/bin" "${tree}/lib" "${tree}/many"
  printf '#!/bin/sh\necho harness tool ran\n' > "${tree}/bin/tool"
  chmod 0755 "${tree}/bin/tool"
  echo "harness data" > "${tree}/lib/data.txt"
  head -c $(( 4 * 1024 * 1024 )) /dev/urandom > "${tree}/big.bin"
  for (( i = 0; i < 300; i++ )); do echo "file ${i}" > "${tree}/many/f${i}.txt"; done
  tar -C "${tree}" -czf "${dir}/harness.tar.gz" .
  python3 - "${dir}/skills.zip" <<'PY'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w") as z:
    info = zipfile.ZipInfo("skill/run.sh")
    info.external_attr = (0o100755 << 16)
    z.writestr(info, "#!/bin/sh\necho skill ran\n")
PY
  head -c $(( 2 * 1024 * 1024 )) /dev/urandom > "${dir}/model.bin"
  python3 - "${dir}/skill.tar" <<'PY'
import io, os, random, sys, tarfile
with tarfile.open(sys.argv[1], "w") as t:
    for i in range(300):
        data = os.urandom(random.randint(512, 8192))
        info = tarfile.TarInfo(f"d{i // 10}/f{i}.bin")
        info.size = len(data)
        t.addfile(info, io.BytesIO(data))
PY
  # The most exports a sandbox holds, plus one.
  for (( i = 0; i <= 16; i++ )); do
    mkdir -p "${work}/kit-${i}"
    echo "kit ${i}" > "${work}/kit-${i}/kit.txt"
    tar -C "${work}/kit-${i}" -cf "${dir}/kit-${i}.tar" .
  done
}

start_toolkit_server() {
  host_v4="$(ip -4 route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' | head -1)"
  [[ -n "${host_v4}" ]] || acc_die "the host has no IPv4 address to serve toolkit sources on"
  # A CA of the run's own, appended to the system bundle the nodes trust.
  openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=acceptance toolkit CA" \
    -keyout "${work}/toolkit-ca.key" -out "${work}/toolkit-ca.crt" > /dev/null 2>&1
  openssl req -newkey rsa:2048 -nodes -subj "/CN=${host_v4}" -keyout "${work}/toolkit.key" \
    -out "${work}/toolkit.csr" > /dev/null 2>&1
  printf 'subjectAltName=IP:%s\n' "${host_v4}" > "${work}/toolkit.ext"
  openssl x509 -req -in "${work}/toolkit.csr" -CA "${work}/toolkit-ca.crt" -CAkey "${work}/toolkit-ca.key" \
    -CAcreateserial -days 2 -extfile "${work}/toolkit.ext" -out "${work}/toolkit.crt" > /dev/null 2>&1 \
    || acc_die "cannot make the toolkit server's certificate"
  cat /etc/ssl/certs/ca-certificates.crt "${work}/toolkit-ca.crt" > "${work}/ca-bundle.pem" 2>/dev/null \
    || cat "${work}/toolkit-ca.crt" > "${work}/ca-bundle.pem"
  # A private address is opened to the nodes' egress for the sources.
  echo "${host_v4}/32" >> "${config_dir}/internal-allow.list"
  make_toolkit_sources
  write_toolkit_server
  acc_start toolkit-server "${report_dir}/toolkit-server.log" python3 "${work}/toolkit_server.py" "${host_v4}" \
    "${toolkit_port}" "${mount_dir}/toolkit-sources" "${work}/toolkit.crt" "${work}/toolkit.key"
  toolkit_server_started=1
  mc_until 10 grep -q serving "${report_dir}/toolkit-server.log" || acc_die "the toolkit source server did not start"
}
toolkit_url() { echo "https://${host_v4}:${toolkit_port}/$1"; }

# ---------------------------------------------------------------------------------------------
# The teardown: the order is the specification.

# The processes that write their metrics as they stop, by the names they were started under.
exit_snapshot_processes() {
  local k
  printf '%s\n' proxy admin api-server
  (( api_replicas )) && echo api-server-2
  if (( store_replicas )); then printf '%s\n' store-a store-b; else echo store; fi
  for (( k = 0; k < nodes; k++ )); do node_stem "$k"; done
}

check_exit_snapshots() {
  local dir="${mount_dir}/metrics"
  acc_check_exit_snapshot admin agentrun-admin "${dir}/agentrun-admin.prom" "${report_dir}" agentrun_admin_rounds_total
  acc_check_exit_snapshot api-server agentrun-api-server "${dir}/agentrun-api-server-1.prom" "${report_dir}" \
    agentrun_api_owner_resolutions_total
  (( api_replicas )) && acc_check_exit_snapshot api-server-2 "agentrun-api-server's second replica" \
    "${dir}/agentrun-api-server-2.prom" "${report_dir}" agentrun_api_owner_resolutions_total
  if (( store_replicas )); then
    acc_check_exit_snapshot store-a "agentrun-store's first replica" "$(store_exit_file "${store_a_port}")" \
      "${report_dir}" agentrun_control_store_calls_total
    acc_check_exit_snapshot store-b "agentrun-store's second replica" "$(store_exit_file "${store_b_port}")" \
      "${report_dir}" agentrun_control_store_calls_total
  else
    acc_check_exit_snapshot store agentrun-store "$(store_exit_file "${store_port}")" "${report_dir}" \
      agentrun_control_store_calls_total
  fi
  acc_check_exit_snapshot proxy agentrun-ingress "${dir}/agentrun-ingress.prom" "${report_dir}" \
    agentrun_ingress_forwards_total
  local k lost=""
  [[ -f "${report_dir}/host-loss/lost-node" ]] && lost="$(cat "${report_dir}/host-loss/lost-node")"
  for (( k = 0; k < nodes; k++ )); do
    if [[ -n "${lost}" && "${node_ids[k]:-}" == "${lost}" ]]; then
      acc_skip "${node_ids[k]}'s exit snapshot: the host-loss drill killed it"
      continue
    fi
    acc_check_exit_snapshot "$(node_stem "$k")" "${node_ids[k]:-$(node_stem "$k")}'s control process" \
      "$(node_run "$k")/metrics/exit.prom" "${report_dir}" agentrun_lane_limit
  done
}

teardown_done=0
teardown() {
  (( teardown_done )) && return
  teardown_done=1
  local k
  if (( keep )); then
    acc_note "--keep: the cell is left running; its processes' pids are beside their logs in ${report_dir}"
  else
    [[ -n "${sub_pid}" ]] && kill -TERM "${sub_pid}" 2>/dev/null
    [[ -n "${dialer_pid:-}" ]] && kill "${dialer_pid}" 2>/dev/null
    [[ -n "${holder_pid:-}" ]] && kill "${holder_pid}" 2>/dev/null
    acc_alone "at end"
    local -a exiting
    mapfile -t exiting < <(exit_snapshot_processes)
    acc_exit_mark "${exiting[@]}"
    acc_stop_checked proxy
    for (( k = 0; k < nodes; k++ )); do
      acc_stop_checked "$(node_stem "$k")"
      stop_net "$k"
    done
    acc_stop_checked admin
    acc_stop_checked api-server
    (( api_replicas )) && acc_stop_checked api-server-2
    if (( store_replicas )); then
      acc_stop_checked store-proxy
      acc_stop_checked store-a
      acc_stop_checked store-b
    else
      acc_stop_checked store
    fi
    (( redis )) && acc_stop redis
    check_exit_snapshots
    acc_kill_on_scratch "${vmm_binary}"
    (( toolkit_server_started )) && acc_stop toolkit-server
    stop_s3
    for (( k = 0; k < nodes; k++ )); do
      acc_close_backings "$(node_run "$k")"
      acc_stop_checked "$(node_stem "$k")-remote"
    done
    [[ -d "${config_dir}" ]] && cp -r "${config_dir}" "${report_dir}/" 2>/dev/null
    [[ -d "${mount_dir}/metrics" ]] && cp -r "${mount_dir}/metrics" "${report_dir}/" 2>/dev/null
    acc_scratch_destroy "${vmm_binary}"
    for (( k = 0; k < nodes; k++ )); do rm -f "$(node_link "$k")"; done
    for (( k = 0; k < nodes; k++ )); do
      acc_cgroup_tree_destroy "$(node_log "$k")"
      acc_native_net_destroy "$(node_log "$k")" "${report_dir}/config/$(node_stem "$k").toml"
    done
    stop_witness
  fi
  acc_result "managed cell acceptance" "${report_dir}"
  exit $?
}

# ---------------------------------------------------------------------------------------------
# Standing the cell up.

acc_alone "at start"
acc_scratch_create_fs "${image}" "${mount_dir}" "${size}" "${scratch_fs}"
trap teardown EXIT
trap on_signal TERM INT HUP
mkdir -p "${secrets}" "${config_dir}" "${certs}" "${work}"
chmod 0711 "${mount_dir}"
if [[ -x scripts/doctor.sh ]]; then
  env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR="${mount_dir}/node" AGENTRUN_ARTIFACT_ROOT="${mount_dir}/node/artifacts" \
    scripts/doctor.sh > "${report_dir}/doctor.log" 2>&1 \
    || acc_die "scripts/doctor.sh failed: $(grep FAIL "${report_dir}/doctor.log" | head -3 | tr '\n' ' ')"
fi
cp --reflink=auto "${rootfs}" "${mount_dir}/rootfs.ext4" && chmod 0444 "${mount_dir}/rootfs.ext4"
if [[ -n "${tools_envd}" ]]; then
  acc_stage_tools "${tools_envd}" "${mount_dir}"
  tools_envd="${ACC_TOOLS}"
fi
acc_stage_tools "${tools}" "${mount_dir}"
tools="${ACC_TOOLS}"
make_secrets
make_certificates
make_deny_file
[[ -n "${cloud_hv}" ]] && make_cpu_template
make_origin_config
write_hold_connection
write_dial_through
signer=ticket-1
node_kids=ticket-1
proxy_kids=ticket-1
for (( k = 0; k < nodes; k++ )); do
  node_config "$k"
  check_node_config "$k"
done
(( toolkits )) && start_toolkit_server
configure ticket-1 ticket-1 ticket-1
start_witness

(( redis )) && start_redis
start_store
tenant_id="$(acc_register_tenant "${store_url}" "${secrets}/store-token" "${tenant}")"
[[ "${tenant_id}" =~ ^[a-z0-9]+$ ]] || acc_die "the store drew no ID for the tenant ${tenant}: ${tenant_id}"
again="$(acc_register_tenant "${store_url}" "${secrets}/store-token" "${tenant}")"
acc_expect "a tenant registered again answers the same ID" "${tenant_id}" "${again}"
if (( paused_relief )); then
  local_tenant_id="$(acc_register_tenant "${store_url}" "${secrets}/store-token" "${local_tenant}")"
fi
if (( toolkits )); then
  status="$(store_call "${secrets}/store-admin-token" PUT /internal/v1/toolkits/hosts "{\"hosts\":[\"${host_v4}\"]}")"
  status_is "the store takes the toolkit source allowlist" 200 "${status}"
fi
(( live_mounts || s3_origin )) && start_s3
# A version boots its tools release's kernel for the backend: the release carries this run's.
if [[ -n "${cloud_hv}" ]]; then
  ACC_TOOLS_KERNELS="${ACC_TOOLS_KERNELS:-cloud-hv:$(uname -m):${cloud_hv_kernel}}"
else
  ACC_TOOLS_KERNELS="${ACC_TOOLS_KERNELS:-firecracker:$(uname -m):${kernel}}"
fi
acc_tools_release "${bin}" "${origin_toml}" "${store_url}" "${secrets}/store-admin-token" cell-tools \
  || acc_die "the tools release cell-tools was not stored, staged and activated"
start_api 1 listen
(( api_replicas )) && start_api 2 listen
start_admin
start_node 0
api_ready 1
(( api_replicas )) && api_ready 2
start_proxy
acc_note "the cell is up: store ${store_url}, API ${api_url}, proxy ${proxy_url}, ${node_ids[0]} at $(node_url 0)"

# ---------------------------------------------------------------------------------------------
# The default path.

default_network() { # [dns servers JSON]: the deployment's default network, with DNS servers named
  local dns=""
  [[ -n "${1-}" ]] && dns=",\"dns\":{\"servers\":$1}"
  printf '{"egress_mode":"native","adapter_profile_version":%s,"inspection":"http_tls_sni","policy":{"restrictions":[]}%s}' \
    "${adapter_version}" "${dns}"
}

first=""
first_ticket=""
section_first_create() {
  acc_note "step 1: a create"
  local status
  status="$(create_retried "$(boot_body)" 40)"
  status_is "a create answers 201 within 40 s" 201 "${status}"
  first="$(field sandbox_id)"
  first_ticket="$(field connect_ticket)"
  acc_expect "the first create is served from the template" template "$(field served_from)"
  [[ -n "${first}" ]] || acc_die "the first create answered no sandbox"

  acc_note "DNS servers a create names"
  local servers id out
  # The most a network names, the only one that answers last: its answer has to come inside the
  # guest's own resolver timeout, which its C library reads in its own way.
  servers="[{\"address\":\"${witness_silent}\",\"port\":${witness_port}},{\"address\":\"${witness_silent_too}\",\"port\":${witness_port}},{\"address\":\"${witness_v6}\",\"port\":${witness_port}}]"
  if id="$(new_sandbox "$(boot_body "" "" ",\"network\":$(default_network "${servers}")")")"; then
    acc_expect "the effective network names the three DNS servers" 3 "$(jpy "${last}" 'len(d["effective_network"]["dns"]["servers"])')"
    resolves_both "a create naming DNS servers (two silent ones first)" "${id}"
    check "the witness logged the guest's UDP and TCP queries, from its IPv6 address" \
      eval 'witness_logged udp 6 && witness_logged tcp 6'
    kill_sandbox "${id}" > /dev/null
  else
    acc_fail "a create naming DNS servers was not served: $(head -c 300 "${last}")"
  fi
  servers='[{"address":"198.51.100.53","port":53}]'
  status="$(create "$(boot_body "" "" ",\"network\":$(default_network "${servers}")")")"
  if [[ "${status}" != 201 ]]; then
    acc_pass "a create naming a DNS server inside the deny set is not served (${status})"
  else
    acc_fail "a create naming 198.51.100.53 was served"
    kill_sandbox "$(field sandbox_id)" > /dev/null
  fi
  # The node refuses the server, as a combination it does not offer.
  acc_expect "its refusal is coded unsupported_combination" unsupported_combination "$(field code)"
  # The refusal is the admission's, before any operation is journaled: the node logs the placed
  # create it failed, with its code.
  check "a node logged the create it refused" mc_logs_have "a placed create failed after its admission"
  check "a node named the refused DNS server" \
    mc_logs_have "a DNS server the node refuses: 198.51.100.53:53: inside the node's deny set"
}

section_snapshot_source() {
  acc_note "the snapshot source"
  local before status
  before="$(listed_count)"
  status="$(create "$(restore_body)")"
  status_is "a restore before the node built its snapshot answers 409" 409 "${status}"
  acc_expect "the refusal is coded snapshot_not_ready" snapshot_not_ready "$(field code)"
  acc_expect "a source that cannot be served boots nothing" "${before}" "$(listed_count)"
  # A snapshot create names no shape: the API server reserves the deployment's default, which
  # a node restoring its own snapshot holds to exactly.
  status="$(node_admin 0 POST /v1/templates/acceptance/startup \
    "{\"vcpus\":${default_vcpus},\"mem_mib\":${default_mem_mib}}")"
  status_is "the node builds its startup snapshot at the deployment's default shape" 200 "${status}"
  status="$(create "$(restore_body)")"
  status_is "a restore once the snapshot exists answers 201" 201 "${status}"
  acc_expect "it is served from the snapshot" snapshot "$(field served_from)"
  local id
  id="$(field sandbox_id)"
  [[ -n "${id}" ]] && kill_sandbox "${id}" > /dev/null
}

net_main_pid() { # <index>: the network unit's MainPID
  local unit
  unit="$(unit_of_pid "$(pid_of "$(node_stem "$1")-net")")"
  [[ -n "${unit}" ]] || return 1
  systemctl show -p MainPID --value "${unit}"
}

hot_upgrade() { # <index>: hands the network process's unit to a successor
  local k="$1" unit old new deadline
  unit="$(unit_of_pid "$(pid_of "$(node_stem "$k")-net")")"
  [[ -n "${unit}" ]] || { acc_fail "the network process of $(node_stem "$k") runs in no unit"; return 1; }
  old="$(systemctl show -p MainPID --value "${unit}")"
  kill -USR2 "${old}"
  deadline=$(( $(acc_now_ms) + 20000 ))
  new="${old}"
  while (( $(acc_now_ms) < deadline )); do
    new="$(systemctl show -p MainPID --value "${unit}")"
    [[ "${new}" != 0 && "${new}" != "${old}" ]] && break
    sleep 0.5
  done
  if [[ "${new}" == 0 || "${new}" == "${old}" ]]; then
    acc_fail "a hot upgrade handed the unit ${unit} to no successor (MainPID ${new})"
    return 1
  fi
  acc_pass "a hot upgrade handed the unit to a successor (${old} -> ${new})"
  if mc_until 30 eval "! kill -0 ${old} 2>/dev/null"; then
    acc_pass "the old network process drained within 30 s"
  else
    acc_fail "the old network process ${old} still runs 30 s after the hot upgrade"
  fi
}

resolves_eventually() { # <label> <id>: resolves both ways within 30 s
  local deadline
  deadline=$(( $(acc_now_ms) + 30000 ))
  while true; do
    if resolves_now "$2"; then
      acc_pass "$1: the guest resolves over UDP and TCP (${dns_answers})"
      return 0
    fi
    (( $(acc_now_ms) >= deadline )) && break
    sleep 2
  done
  acc_fail "$1: the guest does not resolve over both transports: ${dns_answers:-nothing}"
}

section_dns_restore() {
  acc_note "DNS servers a restore names (the witness's IPv4 address)"
  local servers id k status
  servers="[{\"address\":\"${witness_v4}\",\"port\":${witness_port}}]"
  if ! id="$(new_sandbox "$(restore_body ",\"network\":$(default_network "${servers}")")")"; then
    acc_fail "a restore naming DNS servers was not served: $(head -c 300 "${last}")"
    return
  fi
  k="$(owner_index "${id}")"
  k="${k:-0}"
  resolves_both "the restore" "${id}"
  check "the witness logged queries at its IPv4 address" eval 'witness_logged udp 4 && witness_logged tcp 4'
  status="$(pause "${id}" '{"retention":"node_local"}')"
  status_is "a node-local pause answers" 200 "${status}"
  wait_state "${id}" paused 60 || acc_fail "the sandbox did not pause"
  status="$(resume "${id}")"
  status_is "the resume answers" 200 "${status}"
  wait_state "${id}" running 60 || acc_fail "the sandbox did not run again"
  resolves_eventually "after a node-local pause and resume" "${id}"
  stop_net "${k}"
  start_net "${k}"
  resolves_eventually "after a restart of the network process" "${id}"
  if [[ "${ACC_NET_UNIT:-0}" == 1 ]]; then
    hot_upgrade "${k}"
    resolves_eventually "after a hot upgrade" "${id}"
  else
    acc_skip "a hot upgrade: it hands the network process's unit to a successor, and ACC_NET_UNIT=0 was asked for"
  fi
  stop_control "${k}"
  start_control "${k}"
  resolves_eventually "after a control-process restart" "${id}"
  kill_sandbox "${id}" > /dev/null
}

other_id() { # <sandbox id>: the same ID with the last character of its id segment changed
  python3 - "$1" <<'PY'
import sys
parts = sys.argv[1].split("-")
segment = parts[2]
parts[2] = segment[:-1] + ("b" if segment[-1] == "a" else "a")
print("-".join(parts))
PY
}

samples_past() { # <id> <count>: the node stored more samples of it than that; the read in ${last}
  local n
  api GET "/v1/sandboxes/$1/diagnostics" > /dev/null
  n="$(jpy "${last}" 'len(d["samples"])')"
  [[ "${n}" =~ ^[0-9]+$ ]] && (( n > $2 ))
}

section_recorded_restore() {
  acc_note "a recorded restore"
  local id count after
  if ! id="$(new_sandbox "$(restore_body ',"diagnostics":{"enabled":true,"period_secs":1,"watermark_percent":0},"memory_guard":{"early_kill":false}')")"; then
    acc_fail "a recorded restore was not served: $(head -c 300 "${last}")"
    return
  fi
  recorded="${id}"
  # A sample is two drains away: the node's first ask starts the guest's recording and a later
  # one brings what it recorded. The first is waited for, where a sleep would race the drains.
  mc_until 30 samples_past "${id}" 0
  acc_expect "the guard's early kill reaches the guest as asked" false "$(jpy "${last}" 'd["samples"][-1]["sample"]["guard"]["early_kill"]')"
  # A restore is the case that could lose both: the snapshot holds the guard's default.
  acc_expect "the samples keep what the sandbox was sold" "${default_mem_mib}" "$(jpy "${last}" 'd["samples"][0]["instance"]["mem_mib"]')"
  count="$(jpy "${last}" 'len(d["samples"])')"
  pause "${id}" '{"retention":"node_local"}' > /dev/null
  wait_state "${id}" paused 60
  resume "${id}" > /dev/null
  wait_state "${id}" running 60
  # The resumed guest records again from the node's next ask.
  mc_until 30 samples_past "${id}" "${count:-0}"
  after="$(jpy "${last}" 'len(d["samples"])')"
  if [[ "${after}" =~ ^[0-9]+$ && "${count}" =~ ^[0-9]+$ ]] && (( after > count )); then
    acc_pass "it goes on recording after a node-local pause and resume (${count} -> ${after} samples)"
  else
    acc_fail "it stopped recording after a node-local pause and resume (${count} -> ${after})"
  fi
  local status
  status="$(api GET "/v1/sandboxes/$(other_id "${id}")/diagnostics")"
  status_is "the samples of a sandbox ID that names nothing read 404" 404 "${status}"
}

recorded=""
section_recorded_after_end() {
  [[ -n "${recorded}" ]] || return
  kill_sandbox "${recorded}" > /dev/null
  local status
  status="$(api GET "/v1/sandboxes/${recorded}/diagnostics")"
  if [[ "${status}" == 200 ]] && (( $(jpy "${last}" 'len(d["samples"])') > 0 )); then
    acc_pass "a recorded sandbox's samples still read after it ended"
  else
    acc_fail "a recorded sandbox's samples do not read after it ended (${status})"
  fi
}

registry_snapshot() { store_call "${secrets}/store-token" GET /internal/v1/nodes/snapshot; }

live_record() { # <node id>: the live record of a node, from the store's registry
  registry_snapshot > /dev/null
  jpy "${last}" "[n for n in d['nodes'] if n['instance']['node_id'] == '$1'][0]"
}

api_log_names() { # <fixed text> <name>: a line of the first replica's log holds both
  acc_log_plain "$(api_log 1)" 2>/dev/null | grep -F -- "$1" | acc_input_has "$2"
}

section_silent_node() {
  acc_note "a silent admitted node"
  local record uid status dials listed_at listed reloads f="${config_dir}/api-server.toml"
  record="$(live_record "${node_ids[0]}")"
  [[ "${record}" == "{"* ]] || { acc_fail "the store's registry holds no record of ${node_ids[0]}"; return; }
  uid="$(acc_uuid_v7)"
  record="$(python3 - "${record}" "${uid}" <<'PY'
import json, sys
r = json.loads(sys.argv[1])
r["instance"] = {"node_id": "silent-node", "instance_uid": sys.argv[2]}
# A dial that is refused, never one that reaches something.
r["fact_address"] = "http://127.0.0.1:1"
r["control_address"] = "http://127.0.0.1:1"
r["admitted"] = True
tag = r["node_tag"]
# A tag is bound to one node.
r["node_tag"] = tag[:-1] + ("b" if tag[-1] == "a" else "a")
print(json.dumps(r))
PY
)"
  # The replica calls only the nodes that its file admits.
  acc_secret "${secrets}/silent-identity-token"
  acc_secret "${secrets}/silent-control-token"
  cp "${f}" "${work}/api-server.before-silent.toml"
  printf '\n[[nodes]]\nnode_id = "silent-node"\ninstance_uid = "%s"\nidentity_token_file = "%s"\ncontrol_token_file = "%s"\n' \
    "${uid}" "${secrets}/silent-identity-token" "${secrets}/silent-control-token" >> "${f}"
  reloads="$(api_log_count 1 reloaded)"
  check "the replica admits one more node on SIGHUP" reload_replica 1 "${reloads}"
  dials="$(api_metric 1 agentrun_placement_dials_failed_total)"
  status="$(store_call "${secrets}/store-token" POST /internal/v1/registry/nodes "${record}")"
  status_is "the store admits a silent node's record" 200 "${status}"
  # What follows shows something only once the replica knows the node and could not reach it.
  check "the API server tried the silent node" \
    mc_until 60 eval "(( \$(api_metric 1 agentrun_placement_dials_failed_total) > ${dials:-0} ))"
  check "and its log names the node" api_log_names "cannot open a placement channel" silent-node
  local deadline ready=1
  deadline=$(( $(acc_now_ms) + 30000 ))
  while (( $(acc_now_ms) < deadline )); do
    [[ "$(mc_http "${work}/readyz.json" GET "${api_url}/readyz" -)" == 200 ]] || ready=0
    sleep 2
  done
  if (( ready )); then acc_pass "the API server stays ready beside a silent admitted node"; else acc_fail "the API server lost readiness beside a silent admitted node"; fi
  # The reads above took the count since the last one: a node that never answered is not in it.
  acc_expect "the silent node does not count as live" "${nodes}" "$(api_metric 1 agentrun_placement_live_nodes_lowest)"
  # A list asks nodes, and gives up on one that says nothing after 2 s.
  listed_at="$(acc_now_ms)"
  status="$(api GET /v1/sandboxes)"
  listed=$(( $(acc_now_ms) - listed_at ))
  status_is "a list answers beside a silent node" 200 "${status}"
  if (( listed < 4000 )); then
    acc_pass "and within its usual time (${listed} ms)"
  else
    acc_fail "but it took ${listed} ms, above 4000 ms"
  fi
  local id
  if id="$(new_sandbox "$(boot_body)")"; then
    acc_pass "a create is still placed while a silent node is admitted"
    kill_sandbox "${id}" > /dev/null
  else
    acc_fail "no create is placed while a silent node is admitted: $(head -c 300 "${last}")"
  fi
  status="$(store_call "${secrets}/store-admin-token" DELETE "/internal/v1/registry/nodes/silent-node/incarnations/${uid}")"
  status_is "the silent node's incarnation is retired" 200 "${status}"
  cp "${work}/api-server.before-silent.toml" "${f}"
  reloads="$(api_log_count 1 reloaded)"
  check "the replica admits it no longer on SIGHUP" reload_replica 1 "${reloads}"
}

error_code() { jpy "$1" '(d.get("code") or (d.get("error") or {}).get("code") or "") if isinstance(d, dict) else ""'; }

section_tag_twice() {
  acc_note "a tag registered twice"
  local record tag a b uid_a uid_b sa sb outcomes
  record="$(live_record "${node_ids[0]}")"
  tag="$(LC_ALL=C tr -dc 'a-z0-9' < /dev/urandom | head -c 8)"
  uid_a="$(acc_uuid_v7)"
  uid_b="$(acc_uuid_v7)"
  for pair in "tag-twice-a:${uid_a}:a" "tag-twice-b:${uid_b}:b"; do
    IFS=: read -r name uid which <<< "${pair}"
    python3 - "${record}" "${name}" "${uid}" "${tag}" > "${work}/tag-${which}.json" <<'PY'
import json, sys
r = json.loads(sys.argv[1])
r["instance"] = {"node_id": sys.argv[2], "instance_uid": sys.argv[3]}
r["fact_address"] = "http://127.0.0.1:1"
r["control_address"] = "http://127.0.0.1:1"
r["admitted"] = True
r["node_tag"] = sys.argv[4]
print(json.dumps(r))
PY
  done
  mc_http "${work}/tag-a.out" POST "${store_url}/internal/v1/registry/nodes" "${secrets}/store-token" "$(cat "${work}/tag-a.json")" > "${work}/tag-a.status" &
  local pid_a=$!
  mc_http "${work}/tag-b.out" POST "${store_url}/internal/v1/registry/nodes" "${secrets}/store-token" "$(cat "${work}/tag-b.json")" > "${work}/tag-b.status" &
  # The cell's own processes are this shell's children too: only the two posts are waited for.
  wait "${pid_a}" $!
  sa="$(cat "${work}/tag-a.status")"
  sb="$(cat "${work}/tag-b.status")"
  outcomes="$(for s in "${sa}" "${sb}"; do if [[ "${s}" == 200 ]]; then echo admitted; else echo refused; fi; done | sort | tr '\n' ' ')"
  acc_expect "two records with one tag posted at once: one is admitted, one refused" "admitted refused " "${outcomes}"
  local refused_out="${work}/tag-a.out"
  [[ "${sa}" == 200 ]] && refused_out="${work}/tag-b.out"
  acc_expect "the refusal is coded node_tag_taken" node_tag_taken "$(error_code "${refused_out}")"
  python3 - "${record}" "$(acc_uuid_v7)" > "${work}/tag-c.json" <<'PY'
import json, sys
r = json.loads(sys.argv[1])
r["instance"] = {"node_id": "tag-taken", "instance_uid": sys.argv[2]}
r["fact_address"] = "http://127.0.0.1:1"
r["control_address"] = "http://127.0.0.1:1"
print(json.dumps(r))
PY
  local status
  status="$(store_call "${secrets}/store-token" POST /internal/v1/registry/nodes "$(cat "${work}/tag-c.json")")"
  status_is "a record naming the live node's tag answers 409" 409 "${status}"
  acc_expect "it is coded node_tag_taken" node_tag_taken "$(error_code "${last}")"
  store_call "${secrets}/store-admin-token" DELETE "/internal/v1/registry/nodes/tag-twice-a/incarnations/${uid_a}" > /dev/null
  store_call "${secrets}/store-admin-token" DELETE "/internal/v1/registry/nodes/tag-twice-b/incarnations/${uid_b}" > /dev/null
}

section_tickets() {
  acc_note "tickets"
  local k minted url
  k="$(owner_index "${first}")"
  k="${k:-0}"
  check "the create's own ticket upgrades (101)" upgraded "${k}" "${first}" "${first_ticket}"
  minted="$(mint_connect "${first}")"
  [[ -n "${minted}" ]] || acc_fail "the connect route answered no ticket"
  check "a minted connect ticket upgrades" upgraded "${k}" "${first}" "${minted}"
  status_is "a tampered connect ticket is refused" 401 \
    "$(upgrade_status "${k}" "${first}" "$(tamper "${minted}")")"
  url="$(mint_ingress "${first}")"
  [[ -n "${url}" ]] || acc_fail "the ingress route answered no URL"
  serve_http "${first}"
  check "an ingress ticket reaches the guest through the proxy and the node" through "${url}"
  check "a tampered ingress ticket is stopped (401 or 403)" stopped "$(tamper "${url}")"
}

section_public_path() {
  acc_note "a guest's HTTP server through the public ingress"
  local url line
  url="$(mint_ingress "${first}")"
  while IFS= read -r line; do
    case "${line}" in
      PASS*) acc_pass "public path: ${line#PASS }" ;;
      *) acc_fail "public path: ${line#FAIL }" ;;
    esac
  done < <(python3 scripts/public-path.py check "${url}" --client 127.0.0.1 2>&1)
}

section_public_path_moved() { # <id> <capability URL minted before its move> <capability URL of a sandbox that never moved>
  acc_note "a moved sandbox through the public ingress"
  local asked
  asked="$(proxy_count 'agentrun_ingress_api_calls_total{outcome="ok"}')"
  check "after the move the old ticket reaches the guest" through "$2"
  check "and again" through "$2"
  # The node table is read with the same calls, so the owner questions are counted at the lookup.
  acc_note "API calls for the moved sandbox and the node table: $(( $(proxy_count 'agentrun_ingress_api_calls_total{outcome="ok"}') - asked ))"
  asked="$(proxy_count 'agentrun_ingress_lookups_total{source="api"}')"
  check "a third request" through "$2"
  acc_expect "asks no API server" "${asked}" "$(proxy_count 'agentrun_ingress_lookups_total{source="api"}')"
  stop_api 1
  (( api_replicas )) && stop_api 2
  check "with every API server down the moved sandbox answers" through "$2"
  check "and so does one that never moved" through "$3"
  stop_proxy
  start_proxy
  check "an ingress started with every API server down reaches a sandbox on its first node" through "$3"
  check "and answers 503 for the moved one, whose owner only an API server knows" unavailable "$2"
  start_api 1
  (( api_replicas )) && start_api 2
  if mc_until 30 through "$2"; then
    acc_pass "the moved sandbox answers once an API server is back"
  else
    acc_fail "the moved sandbox answers $(ingress_status "$2") with the API servers back"
  fi
}

section_control_restart() {
  acc_note "a control restart cuts no connection"
  local k log restarted
  k="$(owner_index "${first}")"
  k="${k:-0}"
  log="${report_dir}/held-connection.log"
  : > "${log}"
  holder_pid="$(hold_connection "${k}" "${first}" "${log}")"
  if ! mc_until 10 grep -q ' hello_ack' "${log}"; then
    acc_fail "the held connection got no hello_ack: $(tail -2 "${log}" | tr '\n' ' ')"
  fi
  stop_control "${k}"
  start_control "${k}"
  # From here on the new process serves. A frame before it says only that the cut came later.
  restarted="$(date +%s.%N)"
  if mc_until 45 held_through "${log}" "${restarted}"; then
    acc_pass "a guest frame arrived on a connection opened before the control restart"
  else
    acc_fail "no guest frame arrived on the held connection within 45 s of the restart"
  fi
  # And another one: the connection did not end once the new process had looked at it.
  restarted="$(date +%s.%N)"
  if mc_until 45 held_through "${log}" "${restarted}" && held_open "${log}"; then
    acc_pass "the held connection is still open and carries frames"
  else
    acc_fail "the held connection ended after the restart: $(tail -2 "${log}" | tr '\n' ' ')"
  fi
  kill "${holder_pid}" 2>/dev/null
  holder_pid=""
}

upgrade_body() { # <node index> <id> <ticket> <out>: an upgrade's status, its body kept
  local url
  url="$(node_ingress_url "$1")/v1/sandboxes/$2/agent"
  local -a args=(--http1.1 -sS -o "$4" -w '%{http_code}' --max-time 5
    -H "Authorization: Bearer $3" -H "Connection: upgrade" -H "Upgrade: agentrun-vsock")
  mapfile -t -O "${#args[@]}" args < <(tls_args "${url}")
  curl "${args[@]}" "${url}" 2>/dev/null || true
}

restart_control_plane() {
  start_store
  start_api 1
  (( api_replicas )) && start_api 2
  start_admin
}

section_node_restart_plane_down() {
  acc_note "a node restart with the control plane down"
  local k ticket status
  k="$(owner_index "${first}")"
  k="${k:-0}"
  ticket="$(mint_connect "${first}")"
  stop_admin
  stop_api 1
  (( api_replicas )) && stop_api 2
  stop_store
  stop_control "${k}"
  check "with the control plane and the control process down, a connect ticket still upgrades" \
    upgraded "${k}" "${first}" "${ticket}"
  stop_net "${k}"
  start_net "${k}"
  status="$(upgrade_body "${k}" "${first}" "${ticket}" "${work}/net-alone.json")"
  if [[ "${status}" == 503 ]] && grep -q '"retryable":true' "${work}/net-alone.json"; then
    acc_pass "a network process no control process stated the node to answers a retryable 503"
  else
    acc_fail "a network process alone answered ${status}: $(head -c 200 "${work}/net-alone.json")"
  fi
  start_control "${k}"
  if mc_until 30 upgraded "${k}" "${first}" "${ticket}"; then
    acc_pass "the ticket upgrades again, verified from the node's file with no control plane"
  else
    acc_fail "the ticket does not upgrade once the control process is back"
  fi
  restart_control_plane
}

reload_nets() {
  local k
  for (( k = 0; k < nodes; k++ )); do
    [[ -f "$(pid_file_of "$(node_stem "$k")-net")" ]] && acc_reload "$(node_stem "$k")-net"
  done
}

reload_proxy() { # the ingress takes its new file under open connections
  local reloads
  reloads="$(proxy_count 'agentrun_ingress_reloads_total{result="ok"}')"
  acc_reload proxy
  mc_until 10 eval "[[ \"\$(proxy_count 'agentrun_ingress_reloads_total{result=\"ok\"}')\" != '${reloads}' ]]" \
    || acc_fail "the ingress did not reload: $(tail -2 "${report_dir}/proxy.log" | tr '\n' ' ')"
}
restart_apis() {
  stop_api 1
  (( api_replicas )) && stop_api 2
  start_api 1
  (( api_replicas )) && start_api 2
}

section_rotation() {
  acc_note "rotating the ticket key"
  local k old_connect old_ingress new_connect new_ingress
  k="$(owner_index "${first}")"
  k="${k:-0}"
  configure ticket-1 ticket-1,ticket-2 ticket-1,ticket-2
  reload_nets
  reload_proxy
  old_connect="$(mint_connect "${first}")"
  old_ingress="$(mint_ingress "${first}")"
  acc_expect "a ticket minted before the rotation names ticket-1" ticket-1 "$(kid_of "${old_connect}")"
  configure ticket-2 ticket-1,ticket-2 ticket-1,ticket-2
  restart_apis
  new_connect="$(mint_connect "${first}")"
  new_ingress="$(mint_ingress "${first}")"
  acc_expect "a minted ticket names ticket-2" ticket-2 "$(kid_of "${new_connect}")"
  acc_expect "an ingress ticket names ticket-2" ticket-2 "$(kid_of "${new_ingress}")"
  check "the new connect ticket upgrades" upgraded "${k}" "${first}" "${new_connect}"
  check "the old connect ticket upgrades while both keys are listed" upgraded "${k}" "${first}" "${old_connect}"
  check "the new ingress ticket passes" through "${new_ingress}"
  check "the old ingress ticket passes while both keys are listed" through "${old_ingress}"
  configure ticket-2 ticket-2 ticket-1,ticket-2
  reload_nets
  # A reload is heard a moment after it is sent.
  if mc_until 30 unbelieved_upgrade "${k}" "${first}" "${old_connect}"; then
    acc_pass "the node refuses the old connect ticket once it dropped its key"
  else
    acc_fail "the node still takes a ticket of the key it dropped"
  fi
  check "the new connect ticket still upgrades" upgraded "${k}" "${first}" "${new_connect}"
  check "the new ingress ticket still passes" through "${new_ingress}"
  check "the old ingress ticket, which the proxy still accepts, is stopped by the node" stopped "${old_ingress}"
}

traffic_degraded() { # <index>: the readiness answer's traffic_degraded
  mc_http "${work}/readyz-node.json" GET "$(node_url "$1")/readyz" - > /dev/null
  jv "${work}/readyz-node.json" traffic_degraded
}
degraded_is() { [[ "$(traffic_degraded "$1")" == "$2" ]]; }

section_net_grace() {
  acc_note "the network process down past its grace"
  local k
  k="$(owner_index "${first}")"
  k="${k:-0}"
  acc_expect "readiness reports traffic as not degraded" false "$(traffic_degraded "${k}")"
  stop_net "${k}"
  sleep 10
  # The grace is 30 s, which a restart never outlasts.
  acc_expect "ten seconds after the network process stopped, traffic is not yet degraded" false "$(traffic_degraded "${k}")"
  if mc_until 60 degraded_is "${k}" true; then
    acc_pass "past its grace, readiness reports traffic as degraded"
  else
    acc_fail "readiness never reported traffic as degraded with the network process down"
  fi
  start_net "${k}"
  if mc_until 60 degraded_is "${k}" false; then
    acc_pass "once the network process beats, traffic is not degraded"
  else
    acc_fail "traffic is still degraded after the network process came back"
  fi
}

dialer_pid=""
section_net_unit_restart() {
  acc_note "a network-process restart under its unit refuses no connection"
  if [[ "${ACC_NET_UNIT:-0}" != 1 ]]; then
    acc_skip "a network-process restart keeps its listeners only through its unit's descriptor store, and ACC_NET_UNIT=0 was asked for"
    return
  fi
  local k unit old new ticket log deadline tls_spec=""
  k="$(owner_index "${first}")"
  k="${k:-0}"
  unit="$(unit_of_pid "$(pid_of "$(node_stem "$k")-net")")"
  [[ -n "${unit}" ]] || { acc_fail "the network process runs in no unit"; return; }
  ticket="$(mint_connect "${first}")"
  log="${report_dir}/dial-through.log"
  (( tls )) && tls_spec="${certs}/ca.crt,${certs}/drill.crt,${certs}/drill.key"
  python3 "${work}/dial_through.py" 127.0.0.1 "$(node_ingress_port "$k")" "${first}" "${ticket}" 14 "${log}" \
    ${tls_spec:+"${tls_spec}"} &
  dialer_pid=$!
  sleep 2
  old="$(systemctl show -p MainPID --value "${unit}")"
  systemctl kill --signal=KILL --kill-whom=main "${unit}"
  deadline=$(( $(acc_now_ms) + 20000 ))
  new="${old}"
  while (( $(acc_now_ms) < deadline )); do
    new="$(systemctl show -p MainPID --value "${unit}")"
    [[ "${new}" != 0 && "${new}" != "${old}" ]] && break
    sleep 0.2
  done
  [[ "${new}" != 0 && "${new}" != "${old}" ]] || acc_fail "the unit started no new network process after a kill"
  sleep 5
  systemctl restart "${unit}"
  wait "${dialer_pid}"
  # The dialer is gone before the lifecycle steps: its next upgrade would resume a paused sandbox.
  dialer_pid=""
  python3 - "${log}" > "${work}/dial-verdict.txt" <<'PY'
import sys
rows = [l.split() for l in open(sys.argv[1]) if l.strip()]
dials = len(rows)
refused = sum(1 for r in rows if r[2] == "ConnectionRefusedError")
cut = sum(1 for r in rows if r[2] in ("closed", "ConnectionResetError", "BrokenPipeError"))
other = sum(1 for r in rows if r[2] not in ("101", "503", "closed", "ConnectionResetError", "BrokenPipeError", "ConnectionRefusedError"))
longest, start, end = 0.0, None, None
for began, took, outcome in rows:
    began, took = float(began), float(took)
    if outcome == "503":
        start = began if start is None else start
        end = began + took
        longest = max(longest, end - start)
    else:
        start = None
print(dials, refused, cut, other, f"{longest:.1f}")
PY
  local dials refused cut other longest
  read -r dials refused cut other longest < "${work}/dial-verdict.txt"
  if (( dials > 100 )); then acc_pass "the dialer made ${dials} dials"; else acc_fail "the dialer made only ${dials} dials"; fi
  # The unit keeps the data listener: a connection arriving while it restarts waits in the backlog.
  acc_expect "no dial was refused" 0 "${refused}"
  if (( cut <= 2 )); then acc_pass "at most two connections were cut (${cut})"; else acc_fail "${cut} connections were cut"; fi
  acc_expect "no dial ended otherwise" 0 "${other}"
  if python3 -c "import sys; sys.exit(0 if float('${longest}') <= 3.0 else 1)"; then
    acc_pass "the longest run of 503s was ${longest} s (<= 3.0 s)"
  else
    acc_fail "the longest run of 503s was ${longest} s, above 3.0 s"
  fi
}

net_wakes() { # <node index>: the paused sandboxes a connection to the node resumed
  local file="${work}/net-wakes.prom" count
  mc_http "${file}" GET "$(acc_metrics_url "$(node_toml "$1")" network)/metrics" - > /dev/null
  count="$(metric_value "${file}" agentrun_net_wakes_total 'outcome="resumed"')"
  echo "${count:-0}"
}

section_lifecycle() {
  acc_note "the lifecycle"
  local k ticket status woken
  k="$(owner_index "${first}")"
  k="${k:-0}"
  ticket="$(mint_connect "${first}")"
  # The tenant archives at once, and a cell with an origin commits that archive in well under a
  # second, before a poll sees the pause: these pauses stay on the node.
  status="$(pause "${first}" '{"retention":"node_local"}')"
  status_is "a node-local pause answers" 200 "${status}"
  if wait_state "${first}" paused 60; then acc_pass "the sandbox paused on its node"; else acc_fail "the sandbox did not pause"; fi
  status="$(resume "${first}")"
  status_is "a resume answers" 200 "${status}"
  if wait_state "${first}" running 60; then acc_pass "the sandbox runs again"; else acc_fail "the sandbox did not resume"; fi
  k="$(owner_index "${first}")"
  k="${k:-0}"
  check "a ticket from before the pause still upgrades: a ticket names the sandbox, not its run" \
    upgraded "${k}" "${first}" "${ticket}"
  # The upgrade shows a resume only if it found the sandbox paused and the node woke it once.
  status="$(pause "${first}" '{"retention":"node_local"}')"
  status_is "the pause before the upgrade answers" 200 "${status}"
  if wait_state "${first}" paused 60; then
    acc_pass "the sandbox is paused before the upgrade"
  else
    acc_fail "the sandbox is $(state_of "${first}") before the upgrade, not paused"
    return
  fi
  woken="$(net_wakes "${k}")"
  if mc_until 60 upgraded "${k}" "${first}" "$(mint_connect "${first}")"; then
    acc_pass "an upgrade to a paused sandbox resumes it"
  else
    acc_fail "an upgrade to a paused sandbox did not resume it"
  fi
  acc_expect "the node counted one resume by an upgrade" "$(( ${woken:-0} + 1 ))" "$(net_wakes "${k}")"
  if wait_state "${first}" running 30; then acc_pass "the sandbox runs after the upgrade"; else acc_fail "the sandbox is $(state_of "${first}") after the upgrade"; fi
}

# ---------------------------------------------------------------------------------------------
# Resizes: the guest's VMM, its leaf and what the guest sees.

owner_manifest() { # <id>: the owner manifest a driver published for the sandbox's VMM
  local k file
  for (( k = 0; k < nodes; k++ )); do
    for file in "$(node_system_dir "$k")"/vms/*/owner.json; do
      [[ -f "${file}" ]] || continue
      if [[ "$(jv "${file}" owner_lease.sandbox_id)" == "$1" ]]; then
        echo "${file}"
        return 0
      fi
    done
  done
  return 1
}
vmm_pid() { local m; m="$(owner_manifest "$1")" && jv "${m}" pid; }
manifest_mem() { local m; m="$(owner_manifest "$1")" && jv "${m}" spec.size.mem_mib; }
leaf_of() { # <id>: the VMM's cgroup directory
  local pid
  pid="$(vmm_pid "$1")"
  [[ -n "${pid}" ]] || return 1
  echo "/sys/fs/cgroup$(sed -n 's/^0:://p' "/proc/${pid}/cgroup")"
}

vcpu_threads_in_child() { # <id>: how many vCPU threads are in the leaf's vcpus child, of how many
  local pid leaf tid comm total=0 inside=0
  pid="$(vmm_pid "$1")"
  leaf="$(leaf_of "$1")"
  for tid in /proc/"${pid}"/task/*; do
    comm="$(cat "${tid}/comm" 2>/dev/null)"
    [[ "${comm}" == fc_vcpu* || "${comm}" == vcpu* ]] || continue
    total=$(( total + 1 ))
    grep -qx "${tid##*/}" "${leaf}/vcpus/cgroup.threads" 2>/dev/null && inside=$(( inside + 1 ))
  done
  echo "${inside}/${total}"
}

check_vcpu_size() { # <id> <n>
  local id="$1" n="$2" leaf online
  leaf="$(leaf_of "${id}")"
  acc_expect "at ${n} vCPUs the leaf's vcpus child caps them" "$(( n * 100000 )) 100000" "$(cat "${leaf}/vcpus/cpu.max" 2>/dev/null)"
  acc_expect "at ${n} vCPUs all 8 vCPU threads are in the vcpus child" "8/8" "$(vcpu_threads_in_child "${id}")"
  online="$(guest "${id}" 'cat /sys/devices/system/cpu/online' | tr -d '\r')"
  if (( n == 1 )); then
    acc_expect "at 1 vCPU the guest has one CPU online" 0 "${online}"
  else
    acc_expect "at ${n} vCPUs the guest has ${n} CPUs online" "0-$(( n - 1 ))" "${online}"
  fi
}

section_vcpu_resize() {
  acc_note "resizing vCPUs"
  local id status leaf before after used k
  if ! id="$(new_sandbox '{"source":{"kind":"boot","template":"acceptance","vcpus":1,"mem_mib":512,"vcpus_resize":{"max_vcpus":8}}}')"; then
    acc_fail "a resizable create was not served: $(head -c 300 "${last}")"
    return
  fi
  # The VM is built with eight and runs its size: the node caps the vCPU threads, which move
  # themselves into the leaf's vcpus child, and the guest onlines or offlines CPUs to match.
  check_vcpu_size "${id}" 1
  status="$(resize "${id}" '{"vcpus":4}')"
  status_is "a resize to 4 vCPUs answers 200" 200 "${status}"
  acc_expect "with the record at 4" 4 "$(jv "${last}" vcpus)"
  check_vcpu_size "${id}" 4
  guest "${id}" 'for c in /sys/devices/system/cpu/cpu[1-7]/online; do echo 1 > "$c"; done;
    for i in 1 2 3 4 5 6 7 8; do (while :; do :; done) & echo $! >> /tmp/spinners; done' > /dev/null
  leaf="$(leaf_of "${id}")"
  before="$(awk '/^usage_usec/ { print $2 }' "${leaf}/vcpus/cpu.stat")"
  sleep 2
  after="$(awk '/^usage_usec/ { print $2 }' "${leaf}/vcpus/cpu.stat")"
  used="$(python3 -c "print(f'{(${after} - ${before}) / 2e6:.2f}')")"
  if python3 -c "import sys; sys.exit(0 if 2.0 <= ${used} <= 4.4 else 1)"; then
    acc_pass "eight spinners on eight onlined CPUs use ${used} CPUs at a size of 4 (2 to 4.4)"
  else
    acc_fail "eight spinners at a size of 4 used ${used} CPUs, outside 2 to 4.4"
  fi
  guest "${id}" 'kill $(cat /tmp/spinners) 2>/dev/null; rm -f /tmp/spinners' > /dev/null
  status="$(resize "${id}" '{"vcpus":2}')"
  status_is "a resize to 2 vCPUs answers 200" 200 "${status}"
  check_vcpu_size "${id}" 2
  status="$(resize "${id}" '{"vcpus":9}')"
  status_is "a resize past the maximum answers 400" 400 "${status}"
  # A boot that declared no maximum runs exactly its size: its own size changes nothing, and
  # no other is a size of its shape.
  status="$(resize "${first}" "{\"vcpus\":${default_vcpus}}")"
  status_is "a resize of a sandbox made without a maximum to its own size answers 200" 200 "${status}"
  status="$(resize "${first}" "{\"vcpus\":$(( default_vcpus + 1 ))}")"
  status_is "a resize of a sandbox made without a maximum answers 400" 400 "${status}"
  acc_expect "its refusal is coded unsupported_combination" unsupported_combination "$(field code)"
  # A node that dies between moving the cap and recording the size puts back the cap its
  # record names.
  echo "max 100000" > "${leaf}/vcpus/cpu.max"
  k="$(owner_index "${id}")"
  k="${k:-0}"
  stop_control "${k}"
  start_control "${k}"
  leaf="$(leaf_of "${id}")"
  if mc_until 30 eval "[[ \"\$(cat '${leaf}/vcpus/cpu.max')\" == '200000 100000' ]]"; then
    acc_pass "a restarted node puts back the cap its record names (200000 100000)"
  else
    acc_fail "after a restart the cap is $(cat "${leaf}/vcpus/cpu.max"), not 200000 100000"
  fi
  pause "${id}" '{"retention":"node_local"}' > /dev/null
  wait_state "${id}" paused 60
  resume "${id}" > /dev/null
  wait_state "${id}" running 60
  sandbox_get "${id}" > /dev/null
  acc_expect "a pause and resume keep the size" 2 "$(field vcpus)"
  acc_expect "a pause and resume keep the maximum" 8 "$(field vcpus_resize.max_vcpus)"
  check_vcpu_size "${id}" 2
  kill_sandbox "${id}" > /dev/null
}

memtotal_kb() { guest "$1" "awk '/^MemTotal:/ { print \$2 }' /proc/meminfo" | tr -d '\r'; }
damon() { # <id>: "<state> <regions>"
  guest "$1" 'echo "$(cat /sys/kernel/mm/damon/admin/kdamonds/0/state) $(cat /sys/kernel/mm/damon/admin/kdamonds/0/contexts/0/targets/0/regions/nr_regions)"' | tr -d '\r'
}

check_tmpfs_bounds() { # <id> <label>
  local out
  out="$(guest "$1" "total=\$(awk '/^MemTotal:/ { print \$2 }' /proc/meminfo);
    shm=\$(df -k /dev/shm | awk 'NR==2 { print \$2 }'); run=\$(df -k /run | awk 'NR==2 { print \$2 }');
    tmp=no; awk '\$2 == \"/tmp\"' /proc/mounts | grep -q . && tmp=yes; echo \$total \$shm \$run \$tmp" | tr -d '\r')"
  local total shm run tmpmount
  read -r total shm run tmpmount <<< "${out}"
  if [[ "${total}" =~ ^[0-9]+$ && "${shm}" =~ ^[0-9]+$ ]] && (( shm - total / 4 <= 8 && total / 4 - shm <= 8 )); then
    acc_pass "$2: /dev/shm is a quarter of MemTotal (${shm} of ${total} kB)"
  else
    acc_fail "$2: /dev/shm is ${shm} kB against MemTotal ${total} kB"
  fi
  acc_expect "$2: /run is 65536 kB" 65536 "${run}"
  acc_expect "$2: /tmp is not a mount" no "${tmpmount}"
}

section_memory_grow() {
  acc_note "growing memory"
  local id status boot_kb leaf_before leaf_after kb
  status="$(create '{"source":{"kind":"boot","template":"acceptance","vcpus":2,"mem_mib":512,"mem_resize":{"mode":"grow","max_mib":513}}}')"
  status_is "a maximum off the 128 MiB steps answers 400" 400 "${status}"
  if ! id="$(new_sandbox '{"source":{"kind":"boot","template":"acceptance","vcpus":2,"mem_mib":512,"mem_resize":{"mode":"grow","max_mib":2048}}}')"; then
    acc_fail "a growable create was not served: $(head -c 300 "${last}")"
    return
  fi
  acc_expect "the guest agent's DAMON context runs over one region" "on 1" "$(damon "${id}")"
  local ra
  # Twice the optimal I/O size every drive reports. A pmem device reports none and keeps the
  # kernel's own read-ahead, which nothing uses: a filesystem mounted with DAX on it reads no page
  # into the page cache.
  ra="$(guest "${id}" 'for d in /sys/block/*/queue/read_ahead_kb; do case "$d" in */loop*|*/ram*|*/pmem*) ;; *) cat "$d" ;; esac; done | sort -u | tr "\n" " "' | tr -d '\r')"
  acc_expect "every guest drive reads ahead 1024 kB" "1024 " "${ra}"
  if [[ -n "${cloud_hv}" ]] && grep -qw rdseed /proc/cpuinfo; then
    acc_expect "the guest sees no RDSEED on a host that has it" 0 "$(guest "${id}" 'grep -cw rdseed /proc/cpuinfo' | tr -d '\r')"
  fi
  boot_kb="$(memtotal_kb "${id}")"
  leaf_before="$(cat "$(leaf_of "${id}")/memory.max" 2>/dev/null)"
  status="$(resize "${id}" '{"mem_mib":1024}')"
  status_is "a grow to 1024 MiB answers 200" 200 "${status}"
  acc_expect "the owner manifest says 1024 MiB" 1024 "$(manifest_mem "${id}")"
  leaf_after="$(cat "$(leaf_of "${id}")/memory.max" 2>/dev/null)"
  if [[ "${leaf_after}" =~ ^[0-9]+$ && "${leaf_before}" =~ ^[0-9]+$ ]] && (( leaf_after > leaf_before )); then
    acc_pass "the leaf's memory.max rose (${leaf_before} -> ${leaf_after})"
  else
    acc_fail "the leaf's memory.max did not rise (${leaf_before} -> ${leaf_after})"
  fi
  kb="$(memtotal_kb "${id}")"
  acc_expect "MemTotal rose by exactly 524288 kB" 524288 "$(( kb - boot_kb ))"
  acc_expect "DAMON runs over two regions" "on 2" "$(damon "${id}")"
  check_tmpfs_bounds "${id}" "at 1024 MiB"
  # A boot that only grows gives memory back by a pause of its filesystem alone: a conflict.
  # A size above its maximum or between two steps is no size of its shape.
  status="$(resize "${id}" '{"mem_mib":768}')"
  status_is "a resize to 768 MiB, a shrink of a boot that only grows, answers 409" 409 "${status}"
  acc_expect "its refusal is coded lifecycle_conflict" lifecycle_conflict "$(field code)"
  for size in 2176 1100; do
    status="$(resize "${id}" "{\"mem_mib\":${size}}")"
    status_is "a resize to ${size} MiB answers 400" 400 "${status}"
  done
  status="$(resize "${first}" '{"mem_mib":1024}')"
  status_is "a grow of a sandbox made without a maximum answers 400" 400 "${status}"
  pause "${id}" '{"retention":"node_local"}' > /dev/null
  wait_state "${id}" paused 60
  resume "${id}" > /dev/null
  wait_state "${id}" running 60
  sandbox_get "${id}" > /dev/null
  acc_expect "a pause and resume keep 1024 MiB" 1024 "$(field mem_mib)"
  status="$(resize "${id}" '{"mem_mib":2048}')"
  status_is "a grow to 2048 MiB answers 200" 200 "${status}"
  acc_expect "MemTotal is 1572864 kB above boot" 1572864 "$(( $(memtotal_kb "${id}") - boot_kb ))"
  pause "${id}" > /dev/null
  wait_state "${id}" paused 60
  status="$(resume "${id}" '{"mem_mib":1024}')"
  status_is "a resume of memory that names less memory answers 409" 409 "${status}"
  acc_expect "the sandbox stays paused" paused "$(state_of "${id}")"
  resume "${id}" > /dev/null
  wait_state "${id}" running 60
  # Less memory takes a stop.
  status="$(pause "${id}" '{"kind":"filesystem_only","retention":"node_local"}')"
  status_is "a pause to the disk alone answers" 200 "${status}"
  wait_state "${id}" paused 60
  status="$(resume "${id}" '{"mem_mib":640}')"
  status_is "a resume of the disk alone at 640 MiB answers" 200 "${status}"
  wait_state "${id}" running 120
  sandbox_get "${id}" > /dev/null
  acc_expect "the record says 640 MiB" 640 "$(field mem_mib)"
  acc_expect "the owner manifest says 640 MiB" 640 "$(manifest_mem "${id}")"
  kb="$(memtotal_kb "${id}")"
  if [[ "${kb}" =~ ^[0-9]+$ ]] && (( kb <= 640 * 1024 )); then
    acc_pass "the guest booted smaller (MemTotal ${kb} kB)"
  else
    acc_fail "the guest's MemTotal is ${kb} kB, above 640 MiB"
  fi
  kill_sandbox "${id}" > /dev/null
}

write_parallel() {
  cat > "${work}/parallel.py" <<'PY'
"""Sends requests at once and reports each one's status, code and time, one JSON line each."""
import json, ssl, sys, threading, time, urllib.error, urllib.request

token = open(sys.argv[1]).read().strip()
requests = [json.loads(line) for line in open(sys.argv[2]) if line.strip()]
results = [None] * len(requests)


def send(i, r):
    began = time.time()
    request = urllib.request.Request(r["url"], method=r["method"],
                                     data=json.dumps(r["body"]).encode() if r.get("body") is not None else None)
    request.add_header("Authorization", f"Bearer {token}")
    request.add_header("content-type", "application/json")
    request.add_header("Idempotency-Key", f"burst-{time.time_ns()}-{i}")
    status, code, body = "000", "", {}
    try:
        with urllib.request.urlopen(request, timeout=600) as answer:
            status, body = str(answer.status), json.loads(answer.read() or b"{}")
    except urllib.error.HTTPError as error:
        status = str(error.code)
        try:
            body = json.loads(error.read() or b"{}")
            code = body.get("code", "")
        except ValueError:
            pass
    except Exception as error:
        code = type(error).__name__
    results[i] = {"index": i, "status": status, "code": code, "ms": round((time.time() - began) * 1000),
                  "sandbox_id": body.get("sandbox_id", "") if isinstance(body, dict) else ""}


threads = [threading.Thread(target=send, args=(i, r)) for i, r in enumerate(requests)]
for t in threads:
    t.start()
for t in threads:
    t.join()
for r in results:
    print(json.dumps(r))
PY
}

parallel_report() { # <label> <results file> <expected status>: p50/p90/max and refusals; fails on any other status
  python3 - "$1" "$2" "$3" <<'PY'
import json, sys
label, path, expected = sys.argv[1:4]
rows = [json.loads(l) for l in open(path) if l.strip()]
times = sorted(r["ms"] for r in rows)
pick = lambda q: times[min(len(times) - 1, int(q * len(times)))] if times else 0
refusals = {}
for r in rows:
    if r["status"] != expected:
        key = f'{r["status"]} {r["code"]}'.strip()
        refusals[key] = refusals.get(key, 0) + 1
text = ", ".join(f"{k} x{v}" for k, v in sorted(refusals.items())) or "none"
print(f"{label}: {len(rows)} p50 {pick(0.5)} ms p90 {pick(0.9)} ms max {times[-1] if times else 0} ms; refusals {text}")
sys.exit(1 if refusals else 0)
PY
}

section_memory_burst() {
  (( memory_burst > 0 )) || return
  acc_note "a memory burst of ${memory_burst}"
  write_parallel
  local avail_before avail_after i ids=() line
  avail_before="$(awk '/^MemAvailable:/ { print $2 }' /proc/meminfo)"
  : > "${work}/burst-creates.jsonl"
  for (( i = 0; i < memory_burst; i++ )); do
    printf '{"method":"POST","url":"%s/v1/sandboxes","body":{"source":{"kind":"boot","template":"acceptance","vcpus":1,"mem_mib":512,"mem_resize":{"mode":"grow","max_mib":2048}}}}\n' "${api_url}" >> "${work}/burst-creates.jsonl"
  done
  python3 "${work}/parallel.py" "${secrets}/tenant-token" "${work}/burst-creates.jsonl" > "${work}/burst-creates.out"
  if line="$(parallel_report "creates" "${work}/burst-creates.out" 201)"; then acc_pass "memory burst ${line}"; else acc_fail "memory burst ${line}"; fi
  mapfile -t ids < <(python3 -c '
import json, sys
for l in open(sys.argv[1]):
    r = json.loads(l)
    if r["sandbox_id"]:
        print(r["sandbox_id"])' "${work}/burst-creates.out")
  grow_all() { # <mem> <label>
    : > "${work}/burst-grow.jsonl"
    local id
    for id in "${ids[@]}"; do
      printf '{"method":"POST","url":"%s/v1/sandboxes/%s:resize","body":{"mem_mib":%s}}\n' "${api_url}" "${id}" "$1" >> "${work}/burst-grow.jsonl"
    done
    python3 "${work}/parallel.py" "${secrets}/tenant-token" "${work}/burst-grow.jsonl" > "${work}/burst-grow.out"
    if line="$(parallel_report "$2" "${work}/burst-grow.out" 200)"; then acc_pass "memory burst ${line}"; else acc_fail "memory burst ${line}"; fi
  }
  grow_all 1024 "grows to 1024"
  local n=$(( ${#ids[@]} < 8 ? ${#ids[@]} : 8 )) began took status
  : > "${work}/burst-resumes.txt"
  for (( i = 0; i < n; i++ )); do
    pause "${ids[i]}" '{"retention":"node_local"}' > /dev/null
    wait_state "${ids[i]}" paused 60
    began="$(acc_now_ms)"
    status="$(resume "${ids[i]}")"
    if (( i % 2 == 1 )); then
      wait_state "${ids[i]}" running 60
      status="${status}+$(resize "${ids[i]}" '{"mem_mib":1536}')"
    fi
    took=$(( $(acc_now_ms) - began ))
    echo "${i} ${status} ${took}" >> "${work}/burst-resumes.txt"
    acc_note "memory burst: $( (( i % 2 )) && echo 'a resume and a grow to 1536' || echo 'a resume alone') took ${took} ms (${status})"
  done
  grow_all 2048 "grows to 2048"
  avail_after="$(awk '/^MemAvailable:/ { print $2 }' /proc/meminfo)"
  acc_note "memory burst: the host's MemAvailable ${avail_before} kB before, ${avail_after} kB after"
  for id in "${ids[@]}"; do kill_sandbox "${id}" > /dev/null; done
}

node_metrics() { # <index> <out>
  mc_http "$2" GET "$(node_url "$1")/metrics" "${secrets}/$(node_stem "$1")-control-token"
}

disk_pressure_is() { # <level>: the first node states this disk pressure
  node_metrics 0 "${work}/pressure.prom" > /dev/null
  [[ "$(metric_value "${work}/pressure.prom" agentrun_disk_pressure)" == "$1" ]]
}

section_paused_relief() {
  (( paused_relief )) || return
  acc_note "paused relief under disk pressure"
  local kept doomed status used total ballast metrics="${work}/relief.prom"
  if ! kept="$(new_sandbox "$(boot_body)")"; then acc_fail "the archiving tenant's create was not served"; return; fi
  pause "${kept}" '{"retention":"node_local"}' > /dev/null
  wait_state "${kept}" paused 60 || acc_fail "the archiving tenant's sandbox did not pause on the node"
  status="$(mc_http "${last}" POST "${api_url}/v1/sandboxes" "${secrets}/tenant-local-token" "$(boot_body)")"
  status_is "the non-archiving tenant's create answers 201" 201 "${status}"
  doomed="$(field sandbox_id)"
  # Its tenant names no archive target, so the pause stays on its node.
  mc_http "${last}" POST "${api_url}/v1/sandboxes/${doomed}:pause" "${secrets}/tenant-local-token" '{}' > /dev/null
  sleep 5
  read -r total used <<< "$(df -B1 --output=size,used "${mount_dir}" | tail -1)"
  ballast=$(( total * 92 / 100 - used ))
  (( ballast > 0 )) && fallocate -l "${ballast}" "${mount_dir}/ballast"
  local deadline ended=0
  deadline=$(( $(acc_now_ms) + 60000 ))
  while (( $(acc_now_ms) < deadline )); do
    if [[ "$(mc_http "${work}/doomed.json" GET "$(node_url 0)/internal/v1/sandboxes/${doomed}?tenant_id=${local_tenant_id}" \
      "${secrets}/node-control-token")" == 200 ]] && [[ "$(jv "${work}/doomed.json" state)" == terminal_local ]]; then
      ended=1
      break
    fi
    sleep 2
  done
  if (( ended )); then acc_pass "within 60 s the node ended the non-archiving tenant's paused sandbox"; else acc_fail "the node did not end the non-archiving tenant's pause within 60 s"; fi
  acc_expect "its end reason is disk_pressure" disk_pressure "$(jv "${work}/doomed.json" end_reason)"
  node_metrics 0 "${metrics}" > /dev/null
  acc_expect "agentrun_disk_paused_deleted_total is 1" 1 "$(metric_value "${metrics}" agentrun_disk_paused_deleted_total)"
  local bytes
  bytes="$(metric_value "${metrics}" agentrun_disk_paused_deleted_bytes_total)"
  if [[ "${bytes}" =~ ^[0-9]+$ ]] && (( bytes > 0 )); then acc_pass "it deleted ${bytes} bytes"; else acc_fail "agentrun_disk_paused_deleted_bytes_total is ${bytes:-absent}"; fi
  acc_expect "the archiving tenant's pause is kept" paused "$(state_of "${kept}")"
  rm -f "${mount_dir}/ballast"
  check "the node reads its disk as free again" mc_until 60 disk_pressure_is 0
  resume "${kept}" > /dev/null
  if wait_state "${kept}" running 120; then acc_pass "the kept pause resumes once the ballast goes"; else acc_fail "the kept pause did not resume"; fi
  kill_sandbox "${kept}" > /dev/null
}

condemnations() { store_call "${secrets}/store-collector-token" GET "/internal/v1/origins/${origin_id}/condemnations$1"; }
latest_condemnation() { # the latest condemnation with all it took, as JSON
  local id
  condemnations "" > /dev/null
  id="$(jpy "${last}" 'max(c["condemnation_id"] for c in d["condemnations"])')"
  condemnations "/${id}" > /dev/null
  cat "${last}"
}
takes() { # <condemnation, as JSON> <key of an object>: prints whether the condemnation took it
  jpy - "'$2' in [c['key'] for c in d['candidates']]" <<< "$1"
}

collector_lease_passes=0
collect_round() { # <mode>: one round that held the origin's tenure
  write_collector_config "$1"
  local attempt outcome out="${work}/collector-round.log"
  for attempt in 1 2 3 4; do
    # Every run is a holder of its own and none gives its tenure back: the run before keeps the
    # origin until its lease passes.
    mc_until $(( collector_lease_secs + 5 )) eval "(( \$(date +%s) > ${collector_lease_passes} ))"
    env RUST_LOG=agentrun=info,warn "${bin}/agentrun-collector" --config "${config_dir}/collector.toml" \
      --worker-id collector-1 --once > "${out}" 2>&1
    collector_lease_passes=$(( $(date +%s) + collector_lease_secs ))
    cat "${out}" >> "${report_dir}/collector.log"
    # A round that did not hold the tenure collected nothing, and says so: another holder's lease
    # still ran, or the store answered the claim too late for its lease to be trusted.
    outcome="$(sed 's/\x1b\[[0-9;]*m//g' "${out}" | sed -n 's/.* round outcome=\([A-Za-z]*\).*/\1/p' | tail -1)"
    case "${outcome}" in
      ""|NotHeld|Skewed|TenureLost) ;;
      *) return 0 ;;
    esac
    acc_note "the collector's $1 run ${attempt} finished no round that held the origin's tenure (${outcome:-it failed}); another follows the lease"
  done
  acc_fail "the collector finished no $1 round that held the tenure of ${origin_id} in 4 runs: $(tail -1 "${out}" | cut -c1-300)"
}

artifact_record() { # <artifact id>: the store's record in ${last}, in any state; prints the status
  # An API server's read names a reader and answers only what that tenant may restore; the admin
  # worker's reads a record whatever its state.
  store_call "${secrets}/store-admin-token" GET "/internal/v1/artifacts/$1"
}
artifact_state() { # <artifact id>
  artifact_record "$1" > /dev/null
  jv "${last}" state
}

nodes_series() { # <series>: its sum over the nodes that run; "?" where one of them does not say
  local k file value total=0
  for (( k = 0; k < nodes; k++ )); do
    [[ -f "$(pid_file_of "$(node_stem "$k")")" ]] || continue
    file="${work}/series-${k}.prom"
    [[ "$(node_metrics "$k" "${file}")" == 200 ]] || { echo '?'; return; }
    value="$(awk -v name="$1" '$1 == name { print $2 }' "${file}")"
    [[ "${value}" =~ ^[0-9]+$ ]] || { echo '?'; return; }
    total=$(( total + value ))
  done
  echo "${total}"
}
nodes_series_is() { [[ "$(nodes_series "$1")" == "$2" ]]; } # <series> <value>
nodes_hold_one() { # whether a node holds a condemnation
  local held
  held="$(nodes_series agentrun_condemnations_held)"
  [[ "${held}" =~ ^[0-9]+$ ]] && (( held > 0 ))
}

section_collection() {
  (( collection )) || return
  acc_note "collection"
  local status artifact blob root blob_digest root_digest condemned artifact_root
  status="$(pause "${first}" '{"retention":"archived"}')"
  status_is "the first sandbox's archive is accepted" 202 "${status}"
  mc_until 120 eval "[[ \"\$(anchor \"${first}\" > /dev/null; jv \"\${last}\" state)\" == archived ]]" \
    || acc_fail "the first sandbox's anchor is not archived"
  anchor "${first}" > /dev/null
  artifact="$(field artifact_id)"
  # The archive's root on the origin: the key its durable location names.
  artifact_record "${artifact}" > /dev/null
  artifact_root="$(field durable_locations.0)"
  artifact_root="${artifact_root#"origin://${origin_id}/"}"
  # Two uploads no record ever named. An upload is one physical copy, under a key that ends in
  # the copy an uploader minted; the store names the object without it.
  mkdir -p "${origin_dir}/objects" "${origin_dir}/roots"
  head -c 4096 /dev/urandom > "${work}/orphan"
  blob_digest="$(sha256sum "${work}/orphan" | cut -d' ' -f1)"
  blob="${origin_dir}/objects/sha256:${blob_digest}.$(acc_uuid_v7)"
  cp "${work}/orphan" "${blob}"
  head -c 4096 /dev/urandom > "${work}/orphan-root"
  root_digest="$(sha256sum "${work}/orphan-root" | cut -d' ' -f1)"
  root="${origin_dir}/roots/sha256:${root_digest}.$(acc_uuid_v7)"
  cp "${work}/orphan-root" "${root}"
  collect_round dry_run
  check "after a dry run both orphans are still there" eval "[[ -f '${blob}' && -f '${root}' ]]"
  condemned="$(latest_condemnation)"
  acc_expect "the latest condemnation ran dry, and is done" "dry_run purged" "$(jv - mode <<< "${condemned}") $(jv - state <<< "${condemned}")"
  acc_expect "its list names the orphan object" true "$(takes "${condemned}" "blobs/sha256:${blob_digest}")"
  acc_expect "its list names the orphan root" true "$(takes "${condemned}" "roots/sha256:${root_digest}")"
  collect_round observe
  check "after an observing round both orphans are still there" eval "[[ -f '${blob}' && -f '${root}' ]]"
  # The nodes hold it until the next round, and count what touches a copy of it meanwhile.
  condemned="$(latest_condemnation)"
  acc_expect "the latest condemnation observes, and is decided" "observe decided" "$(jv - mode <<< "${condemned}") $(jv - state <<< "${condemned}")"
  acc_expect "it dooms the orphan object, which no node claims" true \
    "$(jpy - "'blobs/sha256:${blob_digest}' in d['doomed']" <<< "${condemned}")"
  acc_expect "it took no archive record" "[]" "$(jv - artifacts <<< "${condemned}")"
  # A copy's key ends in the copy's own ID, which the object's name has not.
  acc_expect "it does not name the root of the archive an anchor holds" false "$(takes "${condemned}" "${artifact_root%.*}")"
  acc_expect "the archive its anchor holds stays ready" ready "$(artifact_state "${artifact}")"
  check "its root is on the origin" eval "[[ '${artifact_root}' == roots/* && -f '${origin_dir}/${artifact_root}' ]]"
  if acc_ported "an enforcing round takes both orphans and leaves the archive"; then
    collect_round enforce
    if [[ ! -e "${blob}" && ! -e "${root}" && "$(artifact_state "${artifact}")" == ready ]]; then
      acc_pass "an enforcing round takes both orphans and leaves the archive"
    else
      acc_fail "an enforcing round left an orphan, or took the archive ($(artifact_state "${artifact}"))"
    fi
  else
    acc_unported "an enforcing round takes both orphans and leaves the archive" \
      "the collector refuses to run in enforce until a cell has observed under load"
  fi
  mc_until 30 nodes_hold_one
  check "the nodes hold it while its archive resumes" nodes_hold_one
  status="$(resume "${first}")"
  status_is "the archive resumes" 200 "${status}"
  wait_state "${first}" running 120 || acc_fail "the archived sandbox did not run again"
  acc_expect "no restore or publication touched a condemned object" 0 \
    "$(nodes_series agentrun_condemned_object_touches_total)"
  acc_expect "no restore was refused" 0 "$(nodes_series agentrun_condemned_reads_refused_total)"
  # The confirm follows the answer, unawaited.
  if mc_until 60 eval "[[ \"\$(artifact_state '${artifact}')\" == deleting ]]"; then
    acc_pass "the resumed archive's artifact goes deleting"
  else
    acc_fail "the resumed archive's artifact is $(artifact_state "${artifact}"), not deleting"
  fi
  # A record let go of a moment ago still reaches its objects: an API server may answer a start
  # from what it read before. Its hour is longer than this drill.
  collect_round observe
  condemned="$(latest_condemnation)"
  acc_expect "a round takes no record let go of within the hour" "[]" "$(jv - artifacts <<< "${condemned}")"
  acc_expect "nor does it name that record's root" false "$(takes "${condemned}" "${artifact_root%.*}")"
  acc_expect "the orphans it finds again are named again" true "$(takes "${condemned}" "blobs/sha256:${blob_digest}")"
  check "the guest restored from the archive still serves" eval "[[ \"\$(guest '${first}' 'echo served' | tr -d '\r')\" == served ]]"
  collection_again "${artifact}"
  # A round gives up what the one before observed, and a dry one leaves nothing to hold.
  collect_round dry_run
  mc_until 30 nodes_series_is agentrun_condemnations_held 0
  acc_expect "the nodes let go of the condemnations that are done: they hold none" 0 "$(nodes_series agentrun_condemnations_held)"
  section_recorded_archived
}

collection_again() { # <the artifact of the archive before>: the same sandbox is archived once more
  local status artifact root
  status="$(pause "${first}" '{"retention":"archived"}')"
  status_is "the sandbox is archived again while its first archive is let go" 202 "${status}"
  if ! mc_until 120 eval "[[ \"\$(anchor '${first}' > /dev/null; jv \"\${last}\" state)\" == archived ]]"; then
    acc_fail "the second archive's anchor is not archived"
    return
  fi
  anchor "${first}" > /dev/null
  artifact="$(field artifact_id)"
  if [[ -n "${artifact}" && "${artifact}" != "$1" ]]; then
    acc_pass "the second archive is an artifact of its own"
  else
    acc_fail "the second archive names ${artifact:-no artifact}, the first one's was $1"
  fi
  acc_expect "the second archive is ready" ready "$(artifact_state "${artifact}")"
  artifact_record "${artifact}" > /dev/null
  root="$(field durable_locations.0)"
  root="${root#"origin://${origin_id}/"}"
  check "its root is on the origin" eval "[[ '${root}' == roots/* && -f '${origin_dir}/${root}' ]]"
  collect_round observe
  acc_expect "a round does not name the second archive's root" false "$(takes "$(latest_condemnation)" "${root%.*}")"
  acc_expect "a round leaves the second archive alone" ready "$(artifact_state "${artifact}")"
  status="$(resume "${first}")"
  status_is "the second archive resumes" 200 "${status}"
  if wait_state "${first}" running 120; then
    acc_pass "the sandbox runs from its second archive"
  else
    acc_fail "the sandbox is $(state_of "${first}") after the second archive's resume"
  fi
}

executions_of() { # the executions the samples in ${last} name, as a sorted JSON list
  jpy "${last}" 'sorted(set(s["execution_id"] for s in d["samples"]))'
}
execution_beyond() { # <id> <JSON list>: its samples name an execution outside the list; the read in ${last}
  api GET "/v1/sandboxes/$1/diagnostics" > /dev/null
  [[ "$(jpy "${last}" "any(s['execution_id'] not in $2 for s in d['samples'])")" == true ]]
}

section_recorded_archived() { # a recorded restore archived and resumed records a new execution
  # A sandbox of its own: the recorded restore of the earlier section has ended by now.
  local id before
  if ! id="$(new_sandbox "$(restore_body ',"diagnostics":{"enabled":true,"period_secs":1,"watermark_percent":0}')")"; then
    acc_fail "a recorded restore to archive was not served: $(head -c 300 "${last}")"
    return
  fi
  mc_until 30 samples_past "${id}" 0
  before="$(executions_of)"
  [[ "${before}" == "["*"]" ]] || before="[]"
  pause "${id}" '{"retention":"archived"}' > /dev/null
  # Paused is not archived: a resume before the archive commits is served from the node's image.
  mc_until 120 anchor_state_is "${id}" archived || acc_fail "the recorded restore's archive did not commit"
  resume "${id}" > /dev/null
  wait_state "${id}" running 120 || acc_fail "the archived recorded restore did not run again: $(head -c 300 "${last}")"
  # The resumed guest records again from the node's next ask.
  if [[ "${before}" != "[]" ]] && mc_until 30 execution_beyond "${id}" "${before}"; then
    acc_pass "a recorded restore archived and resumed records as a new execution ($(executions_of))"
  else
    acc_fail "a recorded restore archived and resumed shows $(executions_of) after ${before}"
  fi
  kill_sandbox "${id}" > /dev/null
}

shrink_and_check() { # <id> <label> <boot kB> <md5>
  local id="$1" label="$2" boot_kb="$3" md5="$4" status leaf_before leaf_after reached
  leaf_before="$(cat "$(leaf_of "${id}")/memory.max" 2>/dev/null)"
  status="$(resize "${id}" '{"mem_mib":512}')"
  status_is "${label}: a shrink to 512 MiB answers 200" 200 "${status}"
  sandbox_get "${id}" > /dev/null
  reached="$(field mem_mib)"
  acc_expect "${label}: the record says 512 MiB" 512 "${reached}"
  acc_expect "${label}: the owner manifest says 512 MiB" 512 "$(manifest_mem "${id}")"
  leaf_after="$(cat "$(leaf_of "${id}")/memory.max" 2>/dev/null)"
  if [[ "${leaf_after}" =~ ^[0-9]+$ && "${leaf_before}" =~ ^[0-9]+$ ]] && (( leaf_after <= leaf_before )); then
    acc_pass "${label}: the leaf's limit did not rise"
  else
    acc_fail "${label}: the leaf's limit went ${leaf_before} -> ${leaf_after}"
  fi
  acc_expect "${label}: MemTotal is back to boot" "${boot_kb}" "$(memtotal_kb "${id}")"
  # A shrink answers the size the guest reached. Where that is not the size asked, what the
  # guest's kernel said of its plugged memory and what its memory holds say why it kept more.
  if [[ "${reached}" != 512 ]]; then
    acc_note "${label}: the guest kept memory: $(guest "${id}" 'dmesg 2>/dev/null | grep -i -E "virtio_mem|offlin|migrat" | tail -n 6;
      grep -E "^(MemTotal|MemFree|MemAvailable|Cached|Shmem|Unevictable|Mlocked):" /proc/meminfo;
      grep -E "^(pgmigrate_success|pgmigrate_fail|compact_fail|thp_migration_fail) " /proc/vmstat;
      grep -E "System RAM \(virtio_mem\)" /proc/iomem;
      tr " " "\n" < /proc/cmdline | grep -E "^(memhp_default_state|memory_hotplug\.)";
      for b in /sys/devices/system/memory/memory*; do echo "$(cat "$b/state") $(cat "$b/valid_zones")"; done | sort | uniq -c | sed "s/^ */blocks: /";
      grep -E "^Node|^ +(present|managed|nr_free_pages|nr_isolated|nr_unevictable) " /proc/zoneinfo | tr -s " " | paste -sd " " -' 2>/dev/null | tr -d '\r' | tr '\n' ';' | head -c 2600)"
  fi
  acc_expect "${label}: the kept file is unchanged" "${md5}" "$(guest "${id}" 'md5sum /dev/shm/kept | cut -d" " -f1' | tr -d '\r')"
  status="$(resize "${id}" '{"mem_mib":1024}')"
  status_is "${label}: a grow to 1024 MiB answers 200" 200 "${status}"
}

section_memory_shrink() {
  acc_note "shrinking memory"
  local id status boot_kb md5
  if ! id="$(new_sandbox '{"source":{"kind":"boot","template":"acceptance","vcpus":2,"mem_mib":512,"mem_resize":{"mode":"grow_and_shrink","max_mib":2048}}}')"; then
    acc_fail "a shrinkable create was not served: $(head -c 300 "${last}")"
    return
  fi
  sandbox_get "${id}" > /dev/null
  acc_expect "its record says how its memory resizes" grow_and_shrink "$(field mem_resize.mode)"
  boot_kb="$(memtotal_kb "${id}")"
  status="$(resize "${id}" '{"mem_mib":2048}')"
  status_is "a grow to 2048 MiB answers 200" 200 "${status}"
  if [[ "${boot_kb}" =~ ^[0-9]+$ ]]; then
    acc_expect "the guest has 1536 MiB more" 1572864 "$(( $(memtotal_kb "${id}") - boot_kb ))"
  else
    acc_fail "the guest's MemTotal at boot did not read (${boot_kb:-nothing})"
  fi
  # Kept in memory: a guest's /dev/shm holds a quarter of what it has, so the drill gives it room
  # for the file.
  md5="$(guest "${id}" 'mount -o remount,size=320m /dev/shm && head -c 268435456 /dev/urandom > /dev/shm/kept && md5sum /dev/shm/kept | cut -d" " -f1' | tr -d '\r')"
  [[ -n "${md5}" ]] || acc_fail "the guest wrote no kept file"
  # A size below the boot memory is one no sandbox of this boot shape runs at: unsupported, as a
  # size above the maximum or between two steps is. Only a boot that grows alone answers a
  # smaller memory as a conflict.
  status="$(resize "${id}" '{"mem_mib":384}')"
  status_is "a shrink below what it booted with answers 400" 400 "${status}"
  acc_expect "its refusal is coded unsupported_combination" unsupported_combination "$(field code)"
  shrink_and_check "${id}" "booted" "${boot_kb}" "${md5}"

  # Paused at 1024 MiB; a memory restore of a grow_and_shrink boot runs at its paused size and is
  # resized to the size its resume names.
  status="$(pause "${id}" '{"retention":"node_local"}')"
  status_is "a node-local pause of it answers" 200 "${status}"
  wait_state "${id}" paused 60 || acc_fail "its pause did not finish: $(head -c 300 "${last}")"
  status="$(resume "${id}" '{"mem_mib":512}')"
  status_is "a resume that names less memory answers" 200 "${status}"
  wait_state "${id}" running 60 || acc_fail "its resume did not finish: $(head -c 300 "${last}")"
  sandbox_get "${id}" > /dev/null
  acc_expect "and runs at it" 512 "$(field mem_mib)"
  status="$(resize "${id}" '{"mem_mib":1024}')"
  status_is "it grows again" 200 "${status}"
  shrink_and_check "${id}" "restored from a local image" "${boot_kb}" "${md5}"

  if (( origin )); then
    status="$(pause "${id}" '{"retention":"archived"}')"
    status_is "an archived pause of it is accepted" 202 "${status}"
    # Paused is not archived: a resume before the archive commits is served from the node's local
    # image, and what follows is about a resume of the archive.
    if mc_until 120 anchor_state_is "${id}" archived; then
      acc_pass "its archive commits"
      # A ticket is issued without reading an owner; a touch needs the guest to run.
      status="$(api POST "/v1/sandboxes/${id}:touch")"
      status_is "a touch of an archived sandbox is refused" 409 "${status}"
      acc_expect "an archived record reads explicit_resume_required until resumed" explicit_resume_required "$(field code)"
      status="$(resume "${id}" '{"mem_mib":1536}')"
      status_is "a resume of its archive that names more memory answers" 200 "${status}"
      if wait_state "${id}" running 120; then
        sandbox_get "${id}" > /dev/null
        acc_expect "and runs at it" 1536 "$(field mem_mib)"
        shrink_and_check "${id}" "resumed from its archive" "${boot_kb}" "${md5}"
      else
        acc_fail "its resume did not finish: $(head -c 300 "${last}")"
      fi
    else
      acc_fail "its archive did not commit within 120 s: the anchor reads $(anchor "${id}" > /dev/null; jv "${last}" state)"
    fi
  else
    acc_skip "a shrink of a sandbox resumed from its archive: this cell has no origin"
  fi
  status="$(kill_sandbox "${id}")"
  status_is "the sandbox whose memory shrinks is killed" 200 "${status}"
}

recorded_orders() { # the startup builds whose recorded order holds a page
  local k count=0
  for (( k = 0; k < nodes; k++ )); do
    count=$(( count + $(acc_log_plain "$(node_log "$k")" 2>/dev/null \
      | grep -F "a startup checkpoint's first reads are recorded" | grep -cE ' pages=[1-9]') ))
  done
  echo "${count}"
}

section_first_reads() {
  acc_note "first reads"
  # A template works without them, so only the log shows that they went missing. A node records an
  # order for a build the cell asked for (a pushed template's), not for its own configured template.
  if mc_logs_have "a startup build's recording failed: its checkpoint has no recorded order"; then
    acc_fail "a node logged a startup build whose recording failed for want of a recorded order"
  elif (( $(recorded_orders) > 0 )); then
    acc_pass "each startup build recorded the order of its first reads ($(recorded_orders) with pages)"
  else
    acc_skip "first reads: the cell asked for no startup build, so none recorded anything (--pushed-template asks for one)"
  fi
}

scrape_check() { # <label> <file> <families...>
  local label="$1" file="$2" missing
  shift 2
  if python3 scripts/validate-exposition.py "${file}" > "${file}.check" 2>&1; then
    acc_pass "${label}: the scrape is a valid exposition"
  else
    acc_fail "${label}: the scrape is not a valid exposition: $(tail -2 "${file}.check" | tr '\n' ' ')"
  fi
  if missing="$(declares_families "${file}" "$@")"; then
    acc_pass "${label}: it declares $*"
  else
    acc_fail "${label}: it does not declare ${missing}"
  fi
}

# The operator's command writes a process's metrics to a new file that only its owner reads.
cli_metrics_check() { # <label> <base-url> <token name> <families...>
  local label="$1" url="$2" token="$3" file mode
  shift 3
  file="${work}/cli-${token}.prom"
  rm -f -- "${file}"
  local -a as=(--endpoint "${url}" --token-file "${secrets}/${token}")
  local -a shown=()
  if [[ "${url}" == https://* ]]; then
    as+=(--ca-file "${certs}/ca.crt")
    [[ -f "${certs}/drill.crt" ]] && shown=(--cert-file "${certs}/drill.crt" --key-file "${certs}/drill.key")
  fi
  if ! "${bin}/agentrun" "${as[@]}" metrics "${shown[@]}" --file "${file}" > "${file}.out" 2>&1; then
    acc_fail "agentrun metrics --file against ${label}: $(tail -1 "${file}.out")"
    return
  fi
  acc_pass "agentrun metrics --file against ${label}"
  mode="$(python3 -c 'import os, sys; print(oct(os.stat(sys.argv[1]).st_mode & 0o777))' "${file}")"
  acc_expect "the dump of ${label} is private to its owner" 0o600 "${mode}"
  scrape_check "the dump of ${label}" "${file}" "$@"
}

section_metrics() {
  acc_note "metrics"
  local k status file url routes routes_total=0 age
  for (( k = 0; k < nodes; k++ )); do
    [[ -f "$(pid_file_of "$(node_stem "$k")")" ]] || continue
    file="${work}/node-${k}.prom"
    status="$(node_metrics "$k" "${file}")"
    status_is "$(node_stem "$k")'s /metrics answers its control token" 200 "${status}"
    scrape_check "$(node_stem "$k")" "${file}" agentrun_events_total agentrun_http_requests_total \
      agentrun_phase_duration_seconds agentrun_launch_plans agentrun_disk_pressure agentrun_native_marks_remaining \
      agentrun_sandboxes agentrun_create_refusals_total agentrun_warm_ready agentrun_warm_takes_total agentrun_condemnations_held
    acc_expect "$(node_stem "$k") states that its network process is up" 1 \
      "$(series_in "${file}" agentrun_net_up)"
    acc_expect "and that the networks' traffic is not degraded" 0 \
      "$(series_in "${file}" agentrun_net_traffic_degraded)"
    url="$(acc_metrics_url "$(node_toml "$k")" network)"
    file="${work}/net-${k}.prom"
    status="$(mc_http "${file}" GET "${url}/metrics" -)"
    status_is "$(node_stem "$k")'s network process serves its metrics" 200 "${status}"
    scrape_check "$(node_stem "$k")'s network process" "${file}" agentrun_net_sessions_open
    acc_expect "$(node_stem "$k")'s network process is connected to its control process" 1 \
      "$(series_in "${file}" agentrun_net_control_connected)"
    routes="$(series_in "${file}" agentrun_net_routes)"
    if [[ "${routes}" =~ ^[0-9]+$ ]]; then
      acc_pass "it states its routes (${routes})"
      routes_total=$(( routes_total + routes ))
    else
      acc_fail "it states no count of its routes: ${routes:-none}"
    fi
  done
  if (( routes_total > 0 )); then
    acc_pass "the network processes route the running sandboxes (${routes_total})"
  else
    acc_fail "no network process has a route while ${first} runs"
  fi
  # Each egress worker serves its metrics on a private socket beside its management socket
  # (net/e/<worker>/management.metrics); one worker of each node is read.
  local sock workers=0
  for (( k = 0; k < nodes; k++ )); do
    [[ -f "$(pid_file_of "$(node_stem "$k")")" ]] || continue
    for sock in "$(node_run "$k")"/net/e/*/management.sock; do
      [[ -S "${sock}" ]] || continue
      workers=$(( workers + 1 ))
      file="${work}/egress-${k}.prom"
      if curl --max-time 5 -sS --fail --unix-socket "${sock%.sock}.metrics" \
        http://localhost/metrics -o "${file}" 2> "${file}.err"; then
        acc_pass "$(node_stem "$k")'s egress worker serves its metrics beside its management socket"
        scrape_check "$(node_stem "$k")'s egress worker" "${file}" agentrun_egress_admissions \
          agentrun_egress_flows_open agentrun_egress_flows_total agentrun_log_events_dropped_total
      else
        acc_fail "$(node_stem "$k")'s egress worker's metrics at ${sock%.sock}.metrics did not read: $(tail -1 "${file}.err")"
      fi
      break
    done
  done
  (( workers > 0 )) || acc_skip "an egress worker's /metrics: no node runs an egress worker"
  file="${work}/store.prom"
  status="$(mc_http "${file}" GET "${store_url}/internal/v1/metrics" "${secrets}/store-scraper-token")"
  status_is "the store's metrics answer the scraper's token" 200 "${status}"
  scrape_check "the store" "${file}" agentrun_events_total agentrun_http_requests_total
  status="$(mc_http "${work}/denied.json" GET "${store_url}/internal/v1/metrics" "${secrets}/store-token")"
  status_is "the store's metrics refuse the API server's token" 403 "${status}"
  status="$(mc_http "${work}/denied.json" GET "${store_url}/internal/v1/nodes/snapshot" "${secrets}/store-scraper-token")"
  status_is "the scraper's token reaches no other store route" 403 "${status}"
  file="${work}/api.prom"
  status="$(mc_http "${file}" GET "${api_url}/internal/v1/metrics" "${secrets}/metrics-scraper-token")"
  status_is "the API server's metrics answer the scraper's token" 200 "${status}"
  scrape_check "the API server" "${file}" agentrun_events_total agentrun_policy_snapshot_age_seconds \
    agentrun_template_reads_total agentrun_warm_refills_total
  age="$(series_in "${file}" agentrun_policy_snapshot_age_seconds)"
  # It polls the store every 5 s, and the store answers.
  if [[ "${age}" =~ ^[0-9]+(\.[0-9]+)?$ ]] && (( ${age%.*} < 30 )); then
    acc_pass "the policy snapshot it serves from is ${age} s old"
  else
    acc_fail "the policy snapshot it serves from is ${age:-of no stated age} s old, not under 30"
  fi
  status="$(mc_http "${work}/denied.json" GET "${api_url}/internal/v1/metrics" "${secrets}/node-identity-token")"
  # A node's identity verifies: it is a credential of another role, not an unknown one.
  status_is "the API server's metrics refuse a node's identity" 403 "${status}"
  file="${work}/proxy.prom"
  status="$(mc_http "${file}" GET "http://127.0.0.1:${proxy_metrics_port}/metrics" -)"
  status_is "the proxy's metrics listener serves" 200 "${status}"
  scrape_check "the proxy" "${file}" agentrun_events_total agentrun_http_requests_total agentrun_http_request_duration_seconds
  status="$(mc_http "${work}/denied.json" GET "${proxy_url}/metrics" -)"
  if [[ "${status}" != 200 ]]; then acc_pass "the proxy's public listener serves no /metrics (${status})"; else acc_fail "the proxy's public listener serves /metrics"; fi
  cli_metrics_check "the API server" "${api_url}" metrics-scraper-token agentrun_template_reads_total
  cli_metrics_check "the store" "${store_url}" store-scraper-token agentrun_http_requests_total
}

certificate_figures() { # a line for each process: its name, the end of its certificate, how often it took a new one
  local k file="${work}/certificates.prom"
  figures() { # <name> <status>
    [[ "$2" == 200 ]] || { printf '%s\tunread\t%s\n' "$1" "$2"; return; }
    printf '%s\t%s\t%s\n' "$1" "$(series_in "${file}" agentrun_tls_certificate_not_after_timestamp_seconds)" \
      "$(series_in "${file}" 'agentrun_tls_renewals_total{result="renewed"}')"
  }
  figures "the API server" "$(mc_http "${file}" GET "${api_url}/internal/v1/metrics" "${secrets}/metrics-scraper-token")"
  figures "the store" "$(mc_http "${file}" GET "${store_url}/internal/v1/metrics" "${secrets}/store-scraper-token")"
  figures "the admin worker" "$(mc_http "${file}" GET "http://127.0.0.1:${admin_metrics_port}/metrics" -)"
  figures "the public ingress" "$(mc_http "${file}" GET "http://127.0.0.1:${proxy_metrics_port}/metrics" -)"
  for (( k = 0; k < nodes; k++ )); do
    figures "$(node_stem "$k")" "$(node_metrics "$k" "${file}")"
    figures "$(node_stem "$k")'s network process" \
      "$(mc_http "${file}" GET "$(acc_metrics_url "$(node_toml "$k")" network)/metrics" -)"
  done
}

# Certificates of 10 minutes, renewed each 4, under requests that cross every hop: client to ingress
# to a node's network process, client to API server to store, and creates, which the API server and
# the node's control process carry out. No process is told: each finds its new files by itself. The
# drill's own certificate stays, for a client reads its two files at each request.
section_renewals() {
  acc_note "certificates that end after 10 minutes, for ${renewals} s"
  local names life=10 every=240 stop="${work}/renewals.stop" result="${report_dir}/renewals-load.json"
  local loaded url load calls began next now status id made=0 refused=0 rounds=0 name ends renewed
  mapfile -t names < <(certificate_names | grep -vx drill)
  # A sandbox that names no lifetime ends after an hour, under a load that may go on for longer.
  loaded="$(new_sandbox "$(boot_body "" "" ",\"lifecycle\":{\"ttl_secs\":$(( renewals + 1800 ))}")")" \
    || acc_die "no sandbox for the load: $(tail -1 "${report_dir}/creates.log")"
  serve_http "${loaded}"
  url="$(MC_INGRESS_TTL=$(( renewals + 1800 )) mint_ingress "${loaded}")"
  [[ -n "${url}" ]] || acc_die "no ingress ticket for the load"
  calls="$(python3 -I - "${url}" "${api_url}" "${secrets}/tenant-token" "${certs}" <<'PY'
import json, sys
url, api, token, certs = sys.argv[1:]
bearer = {"Authorization": "Bearer " + open(token).read().strip()}
files = {"ca": f"{certs}/ca.crt", "cert": f"{certs}/drill.crt", "key": f"{certs}/drill.key"}
print(json.dumps([
    {"name": "ingress", "url": url, "rate": 50, "holds": '"method": "GET"'},
    {"name": "api", "url": api + "/v1/snapshots", "rate": 20, "holds": "{", "headers": bearer, **files},
]))
PY
)"
  rm -f "${stop}"
  python3 scripts/steady-load.py "${calls}" "${stop}" > "${result}" 2> "${report_dir}/renewals-load.log" &
  load=$!
  began="$(date +%s)"
  next="${began}"
  while now="$(date +%s)"; (( now < began + renewals )); do
    if (( now >= next )); then
      scripts/tls-certs.sh --minutes "${life}" "${certs}" "${names[@]}" >> "${report_dir}/tls-certs.log" 2>&1 \
        || { acc_fail "the certificates were not renewed: $(tail -2 "${report_dir}/tls-certs.log" | tr '\n' ' ')"; break; }
      rounds=$(( rounds + 1 ))
      next=$(( next + every ))
    fi
    status="$(create "$(boot_body)")"
    made=$(( made + 1 ))
    id=""
    if [[ "${status}" == 201 ]]; then
      id="$(jv "${last}" sandbox_id)"
      status="$(kill_sandbox "${id}")"
    fi
    if [[ -z "${id}" || "${status}" != 200 ]]; then
      refused=$(( refused + 1 ))
      (( refused <= 5 )) && acc_note "$(date +%T): create ${made} or its kill answered ${status}: $(head -c 300 "${last}")"
    fi
    sleep 1
  done
  touch "${stop}"
  wait "${load}" || acc_fail "the load ended with an error: $(tail -1 "${report_dir}/renewals-load.log")"
  acc_note "LATENCY renewals: ${rounds} rounds of certificates in ${renewals} s; ${made} creates; $(cat "${result}")"
  # A server that stood still loses connections, whatever the certificates did.
  acc_note "renewals: the guest's kernel dropped $(guest "${loaded}" "awk '/^TcpExt:/ { if (!n++) split(\$0, name); else for (i = 2; i <= NF; i++) if (name[i] == \"ListenOverflows\") print \$i }' /proc/net/netstat" | tr -d '\r\n') connections at a full queue"
  acc_expect "the sandbox of the load is ended" 200 "$(kill_sandbox "${loaded}")"
  acc_expect "creates and kills that failed while the certificates changed" 0 "${refused}"
  acc_expect "requests of the load that failed while the certificates changed" 0 \
    "$(jpy "${result}" 'sum(c["failed"] for c in d.values())')"
  check "both loads were served" [ "$(jpy "${result}" 'all(c["served"] > 0 for c in d.values())')" == true ]
  # The certificates of the start have ended, unless a process holds one of 10 years still.
  while IFS=$'\t' read -r name ends renewed; do
    ends="$(awk -v v="${ends}" 'BEGIN { printf "%d", v }')"
    if (( ends > now && ends <= now + life * 60 + 60 && ${renewed:-0} >= rounds - 1 )); then
      acc_pass "${name} took ${renewed} certificates, the last of which ends in $(( ends - now )) s"
    else
      acc_fail "${name} took ${renewed:-no} certificates in ${rounds} rounds, the last of which ends in $(( ends - now )) s"
    fi
  done < <(certificate_figures)
}

section_kill() {
  acc_note "the kill"
  local k url ticket status errors
  k="$(owner_index "${first}")"
  k="${k:-0}"
  # The sections above may outlast an ingress ticket's life, and an expired ticket is refused
  # before the sandbox is looked at.
  url="$(mint_ingress "${first}")"
  ticket="$(mint_connect "${first}")"
  status="$(kill_sandbox "${first}")"
  status_is "the first sandbox is killed" 200 "${status}"
  if mc_until 30 eval "! upgraded '${k}' '${first}' '${ticket}'"; then
    acc_pass "after the kill a connect ticket reaches nothing"
  else
    acc_fail "after the kill a connect ticket still upgrades"
  fi
  # A ticket names the sandbox and no run, so it is still a good one: it reaches nothing because
  # the sandbox ended.
  if mc_until 30 gone "${url}"; then acc_pass "the ingress ticket answers 410 after the kill"; else acc_fail "the ingress ticket answers $(ingress_status "${url}") after the kill"; fi
  local asked
  asked="$(proxy_count 'agentrun_ingress_api_calls_total{outcome="final"}')"
  check "it answers 410 again" gone "${url}"
  acc_expect "and asks no API server for it" "${asked}" "$(proxy_count 'agentrun_ingress_api_calls_total{outcome="final"}')"
  for (( k = 0; k < nodes; k++ )); do
    acc_hub_settled "after the kill, node $(( k + 1 ))" node_network "${k}"
  done
  errors="$(cat "${report_dir}"/*.log 2>/dev/null | sed 's/\x1b\[[0-9;]*m//g' | grep -c ' ERROR ' || true)"
  acc_note "ERROR lines across every log: ${errors}"
}

# ---------------------------------------------------------------------------------------------
# --migration

migrate() { # <id> <target node id|null> [on_timeout] [key]: prints the status; the view in ${last}
  local target=null extra="" key="${4:-mig-$(acc_now_ms)-${RANDOM}}"
  [[ -n "$2" && "$2" != null ]] && target="\"$2\""
  [[ -n "${3-}" ]] && extra=",\"on_timeout\":\"$3\""
  MC_KEY="${key}" migrator POST /internal/v1/migrations \
    "{\"sandbox_id\":\"$1\",\"target_node_id\":${target},\"source_node_id\":null${extra}}"
}

migration_wait() { # <migration id> [secs]: polls until completed or failed; prints the status
  local deadline status=""
  deadline=$(( $(acc_now_ms) + ${2:-240} * 1000 ))
  while (( $(acc_now_ms) < deadline )); do
    migrator GET "/internal/v1/migrations/$1" > /dev/null
    status="$(field status)"
    if [[ "${status}" == completed || "${status}" == failed ]]; then
      echo "${status}"
      return 0
    fi
    sleep 1
  done
  echo "${status:-unanswered}"
  return 1
}

move() { # <id> <target index> [on_timeout] [key]: starts a move and waits; the view in ${last}
  local status mid
  status="$(migrate "$1" "${node_ids[$2]}" "${3-}" "${4-}")"
  if [[ "${status}" != 202 ]]; then
    echo "refused ${status}"
    return 1
  fi
  mid="$(field migration_id)"
  echo "${mid}" > "${work}/last-migration"
  migration_wait "${mid}" 240 > /dev/null
  echo "$(field status) $(field outcome)"
}

roots_count() { # <index>: the *.root files the node laid out under published/objects
  find "$(node_data_dir "$1")/published/objects" -name '*.root' 2>/dev/null | wc -l
}
attempts_count() { # <index>: the custody attempts left under the node's imports
  find "$(node_data_dir "$1")/published/held/attempts" -mindepth 1 -maxdepth 1 2>/dev/null | wc -l
}
holds_live_record() { # <index> <id>: the node holds a running, pausing, paused or archiving record
  local state
  state="$(node_record_state "$1" "$2")"
  [[ "${state}" =~ ^(running|pausing|paused.*|archiving)$ ]]
}
nodes_running() { # <id>: how many nodes say the sandbox runs
  local k n=0
  for (( k = 0; k < nodes; k++ )); do
    [[ -f "$(pid_file_of "$(node_stem "$k")")" ]] || continue
    [[ "$(node_record_state "$k" "$1")" == running ]] && n=$(( n + 1 ))
  done
  echo "${n}"
}
next_node() { echo $(( ($1 + 1) % nodes )); }

write_closure_watcher() {
  cat > "${work}/closure_watcher.py" <<'PY'
"""Tails a log from its current size and stops a process the instant a line appears."""
import os, signal, sys, time

log, needle, pid, ready = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4]
f = open(log, "rb")
f.seek(0, os.SEEK_END)
open(ready, "w").close()
deadline = time.time() + 600
buffer = b""
while time.time() < deadline:
    chunk = f.read()
    if not chunk:
        time.sleep(0.002)
        continue
    buffer += chunk
    if needle.encode() in buffer:
        os.kill(pid, signal.SIGSTOP)
        print(f"stopped {pid} at {time.time():.3f}", flush=True)
        sys.exit(0)
    buffer = buffer[-4096:]
print("never saw the line", flush=True)
sys.exit(1)
PY
}

section_migration() {
  acc_note "migration"
  # Each scrape reads the fewest nodes placement saw live since the last one: once it is all of them,
  # none was missing for a whole interval.
  if mc_until 60 eval "[[ \"\$(api_metric 1 agentrun_placement_live_nodes_lowest)\" == ${nodes} ]]"; then
    acc_pass "the API server has a capacity report from every node of the cell"
  else
    acc_fail "the API server has a capacity report from every node of the cell: expected ${nodes}, got $(api_metric 1 agentrun_placement_live_nodes_lowest)"
  fi
  local id status k t before after mid expires
  if ! id="$(new_sandbox "$(boot_body)")"; then
    acc_fail "the migration's sandbox was not served: $(head -c 300 "${last}")"
    return
  fi
  local body="{\"sandbox_id\":\"${id}\",\"target_node_id\":null,\"source_node_id\":null}"
  status="$(mc_http "${work}/m.json" POST "${api_url}/internal/v1/migrations" - "${body}")"
  status_is "a migration with no credential answers 401" 401 "${status}"
  status="$(mc_http "${work}/m.json" POST "${api_url}/internal/v1/migrations" "${secrets}/tenant-token" "${body}")"
  status_is "a migration with a tenant's credential answers 403" 403 "${status}"
  status="$(migrate "$(other_id "${id}")" null)"
  status_is "a migration of a sandbox that does not exist answers 404" 404 "${status}"

  if (( toolkits )); then
    kill_sandbox "${id}" > /dev/null
    section_toolkits
    return
  fi
  if (( live_mounts )); then
    section_live_mounts_migration
  fi

  # A target that cannot hold the checkpoint.
  k="$(owner_index "${id}")"
  k="${k:-0}"
  t="$(next_node "${k}")"
  before="$(roots_count "${k}")"
  local remote_pid
  remote_pid="$(pid_of "$(node_stem "$t")-remote")"
  kill -STOP "${remote_pid}"
  read -r status outcome <<< "$(move "${id}" "${t}")"
  kill -CONT "${remote_pid}"
  acc_expect "a move to a target that cannot hold the checkpoint fails" failed "${status}"
  acc_expect "it ends running on the source" running_on_source "${outcome}"
  if wait_state "${id}" running 60; then acc_pass "the sandbox runs on the source"; else acc_fail "the sandbox is $(state_of "${id}") after the failed move"; fi
  acc_expect "the source's control API says running" running "$(node_record_state "${k}" "${id}")"
  check "a ticket upgrades at the source" upgraded "${k}" "${id}" "$(mint_connect "${id}")"
  # A server in the guest that moves, and one in a guest that stays.
  local moving_url staying_url
  serve_http "${id}"
  serve_http "${first}"
  moving_url="$(mint_ingress "${id}")"
  staying_url="$(mint_ingress "${first}")"
  check "the guest answers through the public ingress before its move" through "${moving_url}"
  if mc_until 20 eval "(( \$(roots_count ${k}) <= ${before} ))"; then
    acc_pass "the source keeps no root it laid out for the failed move"
  else
    acc_fail "the source keeps $(( $(roots_count "${k}") - before )) root(s) it laid out"
  fi

  # A move and a move back. A sandbox that never left its birth node has no anchor: its own
  # node's record states the deadline a move keeps.
  node_record_state "${k}" "${id}" > /dev/null
  expires="$(field expires_at)"
  check "the running sandbox has a deadline" test "${expires:-9223372036854775807}" != 9223372036854775807
  local api_log_size key imports_before sealed_before
  api_log_size="$(stat -c %s "$(api_log)")"
  imports_before="$(peer_imports "${t}")"
  key="move-${id}-$(acc_now_ms)"
  read -r status outcome <<< "$(move "${id}" "${t}" "" "${key}")"
  mid="$(cat "${work}/last-migration")"
  acc_expect "a move completes" completed "${status}"
  acc_expect "it ends running on the target" running_on_target "${outcome}"
  acc_expect "the view names the source" "${node_ids[k]}" "$(field source_node_id)"
  acc_expect "the view names the target" "${node_ids[t]}" "$(field target_node_id)"
  if tail -c +"$(( api_log_size + 1 ))" "$(api_log)" | acc_input_has "a handoff's target holds its closure"; then
    acc_pass "the target held the closure before the commit"
  else
    acc_fail "the API server logged no a handoff's target holds its closure"
  fi
  # The target imports the closure from the source while the guest is stopped; its remote process
  # logs each import from a peer.
  local imports
  imports=$(( $(peer_imports "${t}") - imports_before ))
  if (( imports > 0 )); then
    acc_pass "the target imported the checkpoint from a peer"
  else
    acc_fail "the target imported the checkpoint from a peer: its remote process logged no import"
  fi
  acc_expect "the target imported it once" 1 "${imports}"
  if mc_until 20 eval "(( \$(roots_count ${k}) <= ${before} ))"; then acc_pass "no root is left on the source"; else acc_fail "roots are left on the source"; fi
  acc_expect "no custody attempt is left on the target" 0 "$(attempts_count "${t}")"
  anchor "${id}" > /dev/null
  acc_expect "the anchor is at the new owner" "${node_ids[t]}" "$(field owner.node_id)"
  acc_expect "the anchor's tenancy is 1" 1 "$(field tenancy)"
  acc_expect "the anchor has nothing pending" null "$(field pending)"
  acc_expect "the anchor keeps its expiry" "${expires}" "$(field expires_at)"
  node_record_state "${t}" "${id}" > /dev/null
  acc_expect "the moved run keeps its deadline" "${expires}" "$(field expires_at)"
  check "a ticket upgrades at the target" upgraded "${t}" "${id}" "$(mint_connect "${id}")"
  if holds_live_record "${k}" "${id}"; then
    acc_fail "the source still holds a live record of the moved sandbox ($(node_record_state "${k}" "${id}"))"
  else
    acc_pass "the source holds no running, pausing, paused or archiving record"
  fi
  migrate "${id}" "${node_ids[t]}" "" "${key}" > /dev/null
  acc_expect "a repeat under the same key answers the same migration" "${mid}" "$(field migration_id)"
  section_public_path_moved "${id}" "${moving_url}" "${staying_url}"
  # The guest that came here runs over memory layers, which a booted one does not.
  local at_stop="a held capture's diff is encoded over its rounds"
  # With no rounds before the stop, the stop seals all that the guest wrote.
  [[ "${ACC_MIGRATION_ROUNDS:-}" == 0 ]] && at_stop="a handoff's memory is sealed"
  sealed_before="$(node_lines "${t}" "${at_stop}" | wc -l)"
  read -r status outcome <<< "$(move "${id}" "${k}")"
  acc_expect "the move back completes" completed "${status}"
  if (( $(node_lines "${t}" "${at_stop}" | wc -l) <= sealed_before )); then
    acc_fail "the source did not log: ${at_stop}"
  elif [[ "${ACC_MIGRATION_ROUNDS:-}" == 0 ]]; then
    local sealed joined unmerged
    sealed="$(node_lines "${t}" "${at_stop}" | tail -1)"
    joined="$(line_field join_pages <<< "${sealed}")"
    unmerged="$(line_field runs_unmerged <<< "${sealed}")"
    # A stop joins no runs but those above the cap: 1,024 up to 4 GiB of guest memory.
    if [[ "${joined}" == 0 ]] || (( ${unmerged:-0} > 1024 )); then
      acc_pass "and sealed the guest's memory at the stop with no join below the run cap (${joined} pages, ${unmerged:-no} runs before)"
    else
      acc_fail "the stop joined ${joined:-an unread number of} pages of ${unmerged:-an unread number of} runs, which the cap does not ask"
    fi
  else
    acc_pass "and the stop had only what the rounds left"
  fi
  # No request came in between, so the ingress still names the node it left.
  local once
  once="$(python3 scripts/public-path.py once "${moving_url}" 2>&1)"
  if [[ "${once}" =~ ^[12]\ 1$ ]]; then
    acc_pass "a body sent after the second move arrives once (tries and arrivals: ${once})"
  else
    acc_fail "a body sent after the second move: ${once}"
  fi
  anchor "${id}" > /dev/null
  acc_expect "the anchor is back at the first node" "${node_ids[k]}" "$(field owner.node_id)"
  acc_expect "the anchor's tenancy is 2" 2 "$(field tenancy)"
  if [[ "${ACC_MIGRATION_ROUNDS:-}" == 0 ]]; then
    if grep -F "a handoff's rounds ended" "$(node_log "${t}")" | acc_input_has "${id}"; then
      acc_fail "with no rounds asked, the source logged rounds for the move back"
    else
      acc_pass "with no rounds asked, the source logged no rounds"
    fi
  fi

  section_source_lost "${id}"
  section_moved_archive "${id}"

  section_handoff_stops
  (( deepest_chain )) && section_deepest_chain
  (( pushed_template )) && section_pushed_template
  section_inline_policy
  section_evacuation
  kill_sandbox "${id}" > /dev/null
}

handoff_settled() { # <migration id>: how many times the API server saw this handoff settle
  acc_log_plain "$(api_log)" 2>/dev/null | grep -F "a handoff settled on its target" | grep -cF "migration=$1"
}

section_source_lost() { # <id>: the source is lost after the handoff committed
  local id="$1" k t target_remote ready lost_at status outcome
  k="$(owner_index "${id}")"
  k="${k:-0}"
  t="$(next_node "${k}")"
  write_closure_watcher
  target_remote="$(pid_of "$(node_stem "$t")-remote")"
  ready="${work}/watcher.ready"
  rm -f "${ready}"
  python3 "${work}/closure_watcher.py" "$(api_log)" "a handoff's target holds its closure" "${target_remote}" "${ready}" \
    > "${report_dir}/closure-watcher.log" 2>&1 &
  local watcher=$!
  mc_until_fast 10 test -f "${ready}"
  status="$(migrate "${id}" "${node_ids[t]}")"
  status_is "the move whose source is lost is accepted" 202 "${status}"
  local mid
  mid="$(field migration_id)"
  wait "${watcher}" || acc_fail "the watcher never saw the target hold the closure"
  # The handoff committed: the source is lost.
  kill -KILL "$(pid_of "$(node_stem "$k")")" "$(pid_of "$(node_stem "$k")-remote")" 2>/dev/null
  lost_at="$(acc_now_ms)"
  acc_expect "the source was lost before the handoff settled on its target" 0 "$(handoff_settled "${mid}")"
  kill -CONT "${target_remote}"
  migration_wait "${mid}" 240 > /dev/null
  check "and the handoff settled after the loss" eval "(( \$(handoff_settled '${mid}') > 0 ))"
  acc_expect "the move completes from the target's own copy" completed "$(field status)"
  acc_expect "it ends running on the target" running_on_target "$(field outcome)"
  acc_expect "the anchor is at the target" "${node_ids[t]}" "$(anchor_owner "${id}")"
  check "a ticket upgrades at the target" upgraded "${t}" "${id}" "$(mint_connect "${id}")"
  # A member's peer entry lives 90 s past the last inventory its remote process stated.
  while (( $(acc_now_ms) < lost_at + 95000 )); do sleep 1; done
  # Its remote process died with its backings: nothing listens to close them, and the next one
  # recovers what is left.
  local learned="published, fetched and imported manifests are learned as held" learned_before
  learned_before="$(node_lines "$k" "${learned}" | wc -l)"
  start_remote "$k"
  start_control "$k"
  acc_wait_ready "$(node_api_port "$k")" "$(node_stem "$k")" 240 || acc_fail "the lost source did not end its recovery"
  local state offered
  state="$(node_record_state "$k" "${id}")"
  if [[ "${state}" == 404 ]] || ! [[ "${state}" =~ ^(running|pausing|resuming|starting)$ ]]; then
    acc_pass "the restarted source runs no guest of the moved sandbox (${state})"
  else
    acc_fail "the restarted source runs the moved sandbox (${state})"
  fi
  if mc_until 60 eval "(( \$(node_lines '$k' '${learned}' | wc -l) > ${learned_before} ))"; then
    offered="$(node_lines "$k" "${learned}" | tail -1)"
    offered="$(( $(line_field learned <<< "${offered}") + $(line_field fetched <<< "${offered}") + $(line_field imported <<< "${offered}") ))"
    if (( offered > 0 )); then
      acc_pass "a restarted node offers again the checkpoints it holds for peers (${offered} manifests)"
    else
      acc_fail "the restarted source holds no manifest to offer its peers"
    fi
  else
    acc_fail "the restarted source learned nothing it holds within 60 s"
  fi
  # Placement weighs a node that came back once its next state frame arrived and its fault score
  # decayed.
  local deadline moved=0
  deadline=$(( $(acc_now_ms) + 60000 ))
  while (( $(acc_now_ms) < deadline )); do
    read -r status outcome <<< "$(move "${id}" "${k}")"
    if [[ "${status}" == completed ]]; then moved=1; break; fi
    if [[ "$(field error.reason)" == target_failed ]]; then
      acc_fail "the move back failed at its target: $(field error.message)"
      return
    fi
    sleep 5
  done
  if (( moved )); then acc_pass "the sandbox moves back to the restarted source"; else acc_fail "the sandbox did not move back within a minute"; fi
}

moved_disk_sum() { # <id>: a digest of the guest's files, read from the disk and not from its page cache
  guest "$1" 'sync; echo 3 > /proc/sys/vm/drop_caches; find /etc /root /moved -xdev -type f -exec md5sum {} + | sort | md5sum' | tr -d '\r'
}

section_moved_archive() { # <id>: the archive of a moved sandbox holds what only its moves carried
  acc_note "a moved sandbox's archive"
  local id="$1" status before memory
  # The older layers of its disk came from a peer: no origin was sent them before this archive.
  guest_writes "${id}" /moved "before the archive" > /dev/null
  memory="$(fill_memory "${id}")"
  before="$(moved_disk_sum "${id}")"
  [[ "${before}" =~ ^[0-9a-f]{32} ]] || acc_fail "the moved guest's files were not read: ${before}"
  status="$(pause "${id}" '{"retention":"archived"}')"
  status_is "an archived pause of a moved sandbox is accepted" 202 "${status}"
  if ! mc_until 120 anchor_state_is "${id}" archived; then
    acc_fail "the archive of a moved sandbox did not commit within 120 s"
    return
  fi
  acc_pass "the archive of a moved sandbox commits"
  status="$(resume "${id}")"
  status_is "it resumes from its archive" 200 "${status}"
  if wait_state "${id}" running 120; then
    acc_expect "it reads the files it had" "${before}" "$(moved_disk_sum "${id}")"
  else
    acc_fail "a moved sandbox did not run again from its archive: $(head -c 300 "${last}")"
    return
  fi
  # The guest wrote nothing to its memory's file since the pause: only the layer the pause sealed
  # holds it, and a move right after the resume carries it.
  moves_its_memory "${id}" "its archive" "${memory}"
  memory="$(fill_memory "${id}")"
  pause "${id}" '{"retention":"node_local"}' > /dev/null
  wait_state "${id}" paused 60
  resume "${id}" > /dev/null
  if wait_state "${id}" running 60; then
    moves_its_memory "${id}" "a pause its node kept" "${memory}"
  else
    acc_fail "a moved sandbox did not run again from a pause its node kept: $(head -c 300 "${last}")"
  fi
}

fill_memory() { # <id>: writes 16 MiB of random bytes into the guest's memory; their digest
  guest "$1" 'head -c 16777216 /dev/urandom > /dev/shm/moved && sha256sum /dev/shm/moved | cut -d" " -f1' | tr -d '\r'
}

moves_its_memory() { # <id> <what it resumed from> <digest>: the memory it had before the pause is its own after a move
  local id="$1" from="$2" before="$3" status t
  [[ "${before}" =~ ^[0-9a-f]{64}$ ]] || acc_fail "the guest's memory was not filled before ${from}: ${before}"
  t="$(owner_index "${id}")"
  t="$(next_node "${t:-0}")"
  read -r status _ <<< "$(move "${id}" "${t}")"
  acc_expect "resumed from ${from}, it moves" completed "${status}"
  acc_expect "and the memory it had before the pause moved with it" "${before}" \
    "$(guest "${id}" 'sha256sum /dev/shm/moved | cut -d" " -f1' | tr -d '\r')"
}

section_handoff_stops() {
  (( ${#stop_rows[@]} > 0 )) || return
  acc_note "handoff stops"
  local tsv="${report_dir}/handoff-stops.tsv" spec mib dirty rate id k t ids=() images_before with_rounds over_part
  printf 'mem_mib\tdirty_mib\tmove\tstatus\tsource_ms\tafter_commit_ms\twall_ms\toutcome\terror\trate_mib_s\trounds\twhy\timage\ttouch_ms\tused_mib\n' > "${tsv}"
  images_before="$(find "$(node_data_dir 0)"/flat-memory/images -mindepth 1 -maxdepth 1 2>/dev/null | wc -l)"
  local dir="/dev/shm"
  [[ -n "${ACC_HANDOFF_DIR:-}" ]] && dir="${ACC_HANDOFF_DIR}"
  row() { # <mib> <dirty> <move> <rate> <image> <id> <source index> <target index> <began>
    local wall=$(( $(acc_now_ms) - $9 )) rounds why line touch used image="$5" artifact
    line="$(node_lines "$7" "a handoff's rounds ended" "$6" | tail -1)"
    rounds="$(line_field rounds <<< "${line}")"
    why="$(line_field end <<< "${line}")"
    artifact="$(line_field artifact <<< "${line}")"
    [[ -n "${artifact}" && -n "$(node_lines "$8" "the rounds' part is sealed and installed" "${artifact}")" ]] && image+=+part
    touch="$(handoff_touch_ms "$6" "${dir}/dirty")"
    used="$(guest "$6" "df -m ${dir} | awk 'NR==2 { print \$3 }'" | tr -d '\r')"
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$(field status)" \
      "$(field stop.source_ms)" "$(field stop.after_commit_ms)" "${wall}" "$(field outcome)" "$(field error.reason)" \
      "${4:-0}" "${rounds}" "${why}" "${image}" "${touch}" "${used}" >> "${tsv}"
    [[ "$(field status)" == completed ]] || acc_fail "handoff stops: the ${3} move of ${1} MiB with ${2} MiB dirty ended $(field status) $(field error.reason)"
  }
  for spec in "${stop_rows[@]}"; do
    IFS=: read -r mib dirty rate <<< "${spec}"
    if ! id="$(new_sandbox "$(boot_body 2 "${mib}")")"; then
      acc_fail "handoff stops: a ${mib} MiB guest was not served"
      continue
    fi
    ids+=("${id}")
    [[ "${dir}" == /dev/shm ]] && guest "${id}" 'mount -o remount,size=50% /dev/shm' > /dev/null
    guest "${id}" "head -c $(( dirty * 1048576 )) /dev/urandom > ${dir}/dirty" > /dev/null
    local on_timeout=""
    if [[ -n "${rate}" ]]; then
      on_timeout=force_complete
      guest "${id}" "nohup sh -c 'i=0; while [ ! -e /tmp/stop-writer ] && [ \$i -lt 120 ]; do head -c $(( rate * 1048576 )) /dev/urandom > ${dir}/rate; i=\$((i + 1)); sleep 1; done' > /dev/null 2>&1 &" > /dev/null
    fi
    k="$(owner_index "${id}")"; k="${k:-0}"
    t="$(next_node "${k}")"
    local began
    began="$(acc_now_ms)"
    move "${id}" "${t}" "${on_timeout}" > /dev/null
    row "${mib}" "${dirty}" booted "${rate}" booted "${id}" "${k}" "${t}" "${began}"
    guest "${id}" "head -c $(( dirty * 1048576 )) /dev/urandom > ${dir}/dirty" > /dev/null
    began="$(acc_now_ms)"
    move "${id}" "${k}" "${on_timeout}" > /dev/null
    row "${mib}" "${dirty}" paged "${rate}" paged "${id}" "${t}" "${k}" "${began}"
    [[ -n "${rate}" ]] && guest "${id}" 'touch /tmp/stop-writer' > /dev/null
  done
  # Every guest at once.
  local n=${#ids[@]} pids=() i
  for (( i = 0; i < n; i++ )); do
    (
      k="$(owner_index "${ids[i]}")"; k="${k:-0}"
      t="$(next_node "${k}")"
      last="${work}/drain-${i}.json"
      began="$(acc_now_ms)"
      move "${ids[i]}" "${t}" > /dev/null
      IFS=: read -r mib dirty rate <<< "${stop_rows[i]}"
      row "${mib}" "${dirty}" "drain-of-${n}" "${rate}" drain "${ids[i]}" "${k}" "${t}" "${began}"
    ) &
    pids+=($!)
  done
  for i in "${pids[@]}"; do wait "${i}"; done
  if (( $(awk -F'\t' 'NR > 1 && $4 != "completed"' "${tsv}" | wc -l) == 0 )); then
    acc_pass "handoff stops: every move completed (handoff-stops.tsv)"
  else
    acc_fail "handoff stops: a move did not complete (handoff-stops.tsv)"
  fi
  # The image column: the kind of move, with +part where the target restored over the part that the
  # move's rounds had filled.
  with_rounds="$(awk -F'\t' 'NR > 1 && $11 > 0' "${tsv}" | wc -l)"
  over_part="$(awk -F'\t' 'NR > 1 && $11 > 0 && $13 ~ /\+part$/' "${tsv}" | wc -l)"
  if (( with_rounds == 0 || over_part > 0 )); then
    acc_pass "handoff stops: ${over_part} of ${with_rounds} moves with rounds were restored over the part their rounds filled"
  else
    acc_fail "handoff stops: none of ${with_rounds} moves with rounds was restored over the part its rounds filled"
  fi
  for id in "${ids[@]}"; do kill_sandbox "${id}" > /dev/null; done
  if mc_until 60 eval "(( \$(find '$(node_data_dir 0)'/flat-memory/images -mindepth 1 -maxdepth 1 2>/dev/null | wc -l) <= ${images_before} ))"; then
    acc_pass "handoff stops: no decoded image of a guest that left stays"
  else
    acc_fail "handoff stops: decoded images of guests that left stay"
  fi
}

handoff_touch_ms() { # <id> <file>: the host-timed read of the file minus an empty exec
  local a b c
  a="$(acc_now_ms)"; guest "$1" "true" > /dev/null; b="$(acc_now_ms)"
  guest "$1" "cat $2 > /dev/null" > /dev/null; c="$(acc_now_ms)"
  echo $(( (c - b) - (b - a) ))
}

stops_of() { # <index>: the node's lines of each move's stop that say how deep the guest's memory chain is, in order
  # The control process seals a stop's layers; the remote process encodes a stop over its rounds.
  { node_lines "$1" "a handoff's memory is sealed"
    acc_log_plain "$(remote_log "$1")" 2>/dev/null | grep -F "a stop is encoded over its rounds"; } | sort -s -k1,1
}

section_deepest_chain() {
  acc_note "a move of a guest at the deepest chain"
  # Each move adds to the guest's memory chain: a layer where the stop captures all that the guest
  # wrote, a generation for each round and one for the stop where rounds ran before it. A chain with
  # no room for another is folded, or begins anew with a stop that captures every page.
  local id k t i line status before after generations deepest=0 folded="" stops
  id="$(new_sandbox "$(boot_body)")" || { acc_fail "the guest of the deepest chain was not served"; return; }
  guest "${id}" 'head -c 16777216 /dev/urandom > /dev/shm/kept' > /dev/null
  before="$(guest "${id}" 'sha256sum /dev/shm/kept | cut -d" " -f1' | tr -d '\r')"
  # A booted guest has no layers yet: its first move gives it some.
  k="$(owner_index "${id}")"
  move "${id}" "$(next_node "${k:-0}")" > /dev/null
  for (( i = 2; i <= 70; i++ )); do
    guest "${id}" "head -c 1048576 /dev/urandom > /dev/shm/written" > /dev/null
    k="$(owner_index "${id}")"; k="${k:-0}"
    t="$(next_node "${k}")"
    stops="$(stops_of "${k}" | wc -l)"
    read -r status _ <<< "$(move "${id}" "${t}")"
    if [[ "${status}" != completed ]]; then
      acc_fail "move ${i} of the guest at ${deepest} generations ended ${status:-unanswered}"
      break
    fi
    line="$(stops_of "${k}" | tail -1)"
    generations="$(line_field generations <<< "${line}")"
    if [[ ! "${generations}" =~ ^[0-9]+$ ]] || (( $(stops_of "${k}" | wc -l) <= stops )); then
      acc_fail "the source of move ${i} logged no stop of it"
      break
    fi
    if (( generations < deepest )) || [[ "$(line_field folds <<< "${line}")" =~ ^[1-9] ]]; then
      folded="${i}"
      break
    fi
    deepest="${generations}"
  done
  if [[ -n "${folded}" ]]; then
    acc_pass "a guest's memory chain climbs to ${deepest} generations and move ${folded} finds it folded to ${generations}"
  else
    acc_fail "no move found the guest's memory chain folded (${deepest} generations)"
  fi
  after="$(guest "${id}" 'sha256sum /dev/shm/kept | cut -d" " -f1' | tr -d '\r')"
  acc_expect "the 16 MiB it wrote before the climb are unchanged" "${before:-unread}" "${after}"
  kill_sandbox "${id}" > /dev/null
}

register_pushed() { # <name>: publishes the cell's template image and registers it under the tenant
  local reg="${work}/pushed-registration.json"
  "${bin}/agentrun-remote-image" publish --dir "${ACC_OVERLAY_OBJECTS}" --origin "${origin_toml}" \
    --manifest "$(jv "${ACC_OVERLAY_REPORT}" manifest_digest)" --backend "${template_backend}" \
    > "${reg}" 2>> "${report_dir}/remote-image.log" || { acc_fail "agentrun-remote-image publish failed"; return 1; }
  local status
  status="$(api PUT "/v1/templates/${tenant_id}/$1" "$(cat "${reg}")")"
  status_is "the template ${tenant_id}/$1 is registered" 201 "${status}"
}

operation_wait() { # <operation id> [secs]: polls until it settles; prints the state
  local deadline state=""
  deadline=$(( $(acc_now_ms) + ${2:-600} * 1000 ))
  while (( $(acc_now_ms) < deadline )); do
    api GET "/v1/operations/$1" > /dev/null
    state="$(field state)"
    [[ "${state}" =~ ^(succeeded|failed|cancelled)$ ]] && break
    sleep 2
  done
  echo "${state}"
}

section_pushed_template() {
  acc_note "a pushed template"
  register_pushed pushed || return
  local status op id k t sum before artifact line
  status="$(api POST "/v1/templates/${tenant_id}/pushed/startup" "{\"vcpus\":${default_vcpus},\"mem_mib\":${default_mem_mib}}")"
  status_is "the pushed template's startup build is accepted" 202 "${status}"
  op="$(field operation_id)"
  acc_expect "the startup build succeeds" succeeded "$(operation_wait "${op}")"
  # The build's node records the order a first restore reads the checkpoint's memory in, before
  # the build ends.
  check "a node recorded the pushed startup checkpoint's first reads" eval '(( $(recorded_orders) > 0 ))'
  artifact="$(pushed_startup pushed)"
  pushed_at_hot "${artifact:-none}"
  section_pushed_at_head
  status="$(api PUT "/v1/templates/${tenant_id}/pushed/distribution" '{"level":"full"}')"
  status_is "the template goes to full" 200 "${status}"
  # The build's node links the image of its own build and has nothing left to lay out, so nobody
  # waits for it. The others are ready before their image is built.
  mc_until 300 pushed_decoded "${artifact:-none}"
  local decoded
  decoded="$(pushed_decoders "${artifact:-none}")"
  if (( decoded >= nodes - 1 && decoded > 0 )); then
    acc_pass "each node that holds the startup snapshot whole and did not build it decodes it into a flat image (${decoded} of ${nodes})"
  else
    acc_fail "${decoded} of ${nodes} nodes decoded the startup snapshot they hold whole into a flat image"
  fi
  if ! id="$(new_sandbox "{\"source\":{\"kind\":\"restore\",\"from\":{\"kind\":\"startup\"},\"template\":\"${tenant_id}/pushed\"}}")"; then
    acc_fail "a restore of the pushed template was not served: $(head -c 300 "${last}")"
    return
  fi
  before="$(guest "${id}" 'head -c 67108864 /dev/urandom > /dev/shm/pushed && sha256sum /dev/shm/pushed | cut -d" " -f1' | tr -d '\r')"
  for leg in there back; do
    k="$(owner_index "${id}")"; k="${k:-0}"
    t="$(next_node "${k}")"
    read -r status _ <<< "$(move "${id}" "${t}")"
    acc_expect "the pushed guest's move ${leg} completes" completed "${status}"
    if grep -F "a handoff's rounds ended" "$(node_log "${k}")" | grep -F "${id}" | tail -1 | grep -qE 'rounds=[1-9]'; then
      acc_pass "its source logged the handoff's rounds"
    else
      acc_fail "its source logged no a handoff's rounds ended with rounds 1 to 9"
    fi
    line="$(node_lines "${k}" "a handoff's rounds ended" "${id}" | tail -1)"
    acc_expect "and each of its rounds cut the guest's disk" true "$(line_field root_cuts <<< "${line}")"
    if [[ -n "$(node_lines "${t}" "the rounds' part is sealed and installed" "artifact=$(line_field artifact <<< "${line}")")" ]]; then
      acc_pass "its target placed the rounds into a part over its image of the template"
    else
      acc_fail "its target logged no part of the rounds of $(line_field artifact <<< "${line}")"
    fi
  done
  sum="$(guest "${id}" 'sha256sum /dev/shm/pushed | cut -d" " -f1' | tr -d '\r')"
  acc_expect "the 64 MiB the guest wrote is unchanged" "${before}" "${sum}"
  kill_sandbox "${id}" > /dev/null
}

pushed_ready() { # <index> <artifact> <level>: the node holds the pushed checkpoint, laid out at that level
  [[ -n "$(node_lines "$1" "a pushed startup checkpoint is ready" "artifact=$2 level=$3")" ]]
}

pushed_decoders() { # <artifact>: how many nodes hold it whole and decoded it into a flat image
  local k count=0
  for (( k = 0; k < nodes; k++ )); do
    pushed_ready "$k" "$1" Full || continue
    [[ -n "$(node_lines "$k" "a flat memory image is built" "artifact=$1" | grep -F 'pushed=true')" ]] \
      && count=$(( count + 1 ))
  done
  echo "${count}"
}

pushed_decoded() { # <artifact>: each node but the build's did
  local count
  count="$(pushed_decoders "$1")"
  (( count > 0 && count >= nodes - 1 ))
}

remote_metric() { # <index> <family>: its value on the node's remote process, 0 where it has none
  mc_http "${work}/remote-metric.prom" GET "$(acc_metrics_url "$(node_toml "$1")" remote)/metrics" - > /dev/null
  metric_or_zero "${work}/remote-metric.prom" "$2"
}

pushed_at_hot() { # <artifact>: a template's level from its registration
  local k held=0 i id founds seen=() ids=() second="" rose=""
  for (( k = 0; k < nodes; k++ )); do
    mc_until 180 pushed_ready "$k" "$1" Hot && held=$(( held + 1 ))
  done
  acc_expect "every node laid out the template at hot" "${nodes}" "${held}"
  # Among one more guest than there are nodes, two share a node: its second maps the devices that
  # its first founded.
  for (( i = 0; i <= nodes; i++ )); do
    founds=()
    for (( k = 0; k < nodes; k++ )); do founds[k]="$(remote_metric "$k" agentrun_remote_device_founds_total)"; done
    id="$(new_sandbox "{\"source\":{\"kind\":\"restore\",\"from\":{\"kind\":\"startup\"},\"template\":\"${tenant_id}/pushed\"}}")" \
      || { acc_fail "a guest of the template at hot was not served: $(head -c 300 "${last}")"; break; }
    ids+=("${id}")
    guest "${id}" true > /dev/null || acc_fail "a guest of the template at hot does not answer"
    k="$(owner_index "${id}")"; k="${k:-0}"
    if [[ -n "${seen[k]:-}" ]]; then
      second="${k}"
      rose=$(( $(remote_metric "$k" agentrun_remote_device_founds_total) - founds[k] ))
      break
    fi
    seen[k]=1
  done
  if [[ -n "${second}" ]]; then
    acc_expect "a second guest at hot on one node founds no device (it maps the first one's)" 0 "${rose}"
  fi
  for id in "${ids[@]}"; do kill_sandbox "${id}" > /dev/null; done
}

section_pushed_at_head() { # a template at head is held by its chain alone, with none of its data
  local status artifact chain k held=0 filled=0 built=""
  register_pushed pushed-head || return
  status="$(api PUT "/v1/templates/${tenant_id}/pushed-head/distribution" '{"level":"head"}')"
  status_is "a template goes to head before its startup build" 200 "${status}"
  status="$(api POST "/v1/templates/${tenant_id}/pushed-head/startup" "{\"vcpus\":${default_vcpus},\"mem_mib\":${default_mem_mib}}")"
  status_is "its startup build is accepted" 202 "${status}"
  acc_expect "the startup build of the template at head succeeds" succeeded "$(operation_wait "$(field operation_id)")"
  artifact="$(pushed_startup pushed-head)"
  for (( k = 0; k < nodes; k++ )); do
    mc_until 120 pushed_ready "$k" "${artifact:-none}" Head && held=$(( held + 1 ))
  done
  acc_expect "every node laid out the template at head" "${nodes}" "${held}"
  chain="$(for (( k = 0; k < nodes; k++ )); do node_lines "$k" "a pushed startup checkpoint is ready" "artifact=${artifact:-none}"; done \
    | line_field memory | tail -1)"
  # Two hydration passes.
  sleep 12
  for (( k = 0; k < nodes; k++ )); do
    [[ -n "$(node_lines "$k" "a hydration fill ended" "key=memory-${chain:-none}" | grep -E ' filled=[1-9]')" ]] \
      && filled=$(( filled + 1 )) && built+=" ${k}"
  done
  if [[ -z "${chain}" ]]; then
    acc_fail "no node named the memory chain of the checkpoint at head"
  else
    acc_expect "no node filled the data of the template at head (nodes that did:${built:- none})" 0 "${filled}"
  fi
}

pushed_startup() { # <name>: the artifact of the template's first startup checkpoint
  api GET "/v1/templates/${tenant_id}/$1" > /dev/null
  field startups.0.artifact_id
}

section_live_mounts_migration() {
  # A guest with a shared-write mount of the livemount bucket moves with an
  # open file, and its writes land in the bucket.
  local id mount live
  mount='{"name":"live","guest_path":"/mnt/live","source":{"kind":"provider","provider":"s3","volume":"livemount","subpath":"users/a","access":"shared_write","secret_ref":"livemount"},"snapshot_policy":"excluded"}'
  live='{"delivery":"nfs","capture":"remount_on_resume","hold_budget_ms":2000}'
  if ! id="$(new_sandbox "$(boot_body "" "" ",\"mounts\":[${mount}],\"live_fs\":${live}")")"; then
    acc_fail "a create with a live mount was not served: $(head -c 300 "${last}")"
    return
  fi
  guest "${id}" 'echo before > /mnt/live/moved.txt' > /dev/null
  move "${id}" "$(next_node "$(owner_index "${id}")")" > /dev/null
  acc_expect "the mount follows the move" before "$(guest "${id}" 'cat /mnt/live/moved.txt' | tr -d '\r')"
  kill_sandbox "${id}" > /dev/null
}

policy_reads_of() { # <node index> <source>: the inline policies the node read from it; "?" where it does not say
  local file="${work}/policy-reads.prom" value
  [[ "$(node_metrics "$1" "${file}")" == 200 ]] || { echo '?'; return; }
  value="$(awk -v name="agentrun_network_policy_content_reads_total{source=\"$2\"}" '$1 == name { print $2 }' "${file}")"
  [[ "${value}" =~ ^[0-9]+$ ]] && echo "${value}" || echo '?'
}
policy_reads_mark() { # remembers what each node read from the control plane so far
  local i
  policy_reads=()
  for (( i = 0; i < nodes; i++ )); do
    policy_reads[i]="$(policy_reads_of "${i}" control_plane)"
  done
}
policy_reads_none() { # every node read no inline policy from the control plane since the mark
  local i now
  for (( i = 0; i < nodes; i++ )); do
    now="$(policy_reads_of "${i}" control_plane)"
    [[ "${now}" == '?' ]] && now="a node that does not say"
    acc_expect "${node_ids[i]} read no inline policy from the control plane" "${policy_reads[i]}" "${now}"
  done
}

section_inline_policy() {
  acc_note "an inline policy restored from the checkpoint's closure"
  local network id k t carried
  policy_reads_mark
  network="{\"egress_mode\":\"native\",\"adapter_profile_version\":${adapter_version},\"inspection\":\"http_tls_sni\",\"policy\":{\"restrictions\":[],\"inline\":{\"allow\":{\"mode\":\"unrestricted\"},\"deny\":[{\"transport\":\"tcp\",\"cidrs\":[\"192.0.2.0/24\"]}]}},\"dns\":{\"servers\":[{\"address\":\"${witness_v6}\",\"port\":${witness_port}}]}}"
  if ! id="$(new_sandbox "$(boot_body "" "" ",\"network\":${network}")")"; then
    acc_fail "a create with an inline policy was not served: $(head -c 300 "${last}")"
    return
  fi
  resolves_both "with an inline policy" "${id}"
  k="$(owner_index "${id}")"; k="${k:-0}"
  t="$(next_node "${k}")"
  carried="$(policy_reads_of "${t}" closure)"
  read -r status _ <<< "$(move "${id}" "${t}")"
  acc_expect "it moves to a node that never held the policy" completed "${status}"
  resolves_both "after the move" "${id}"
  [[ "${carried}" == '?' ]] || carried=$(( carried + 1 ))
  acc_expect "its new node read the policy from the checkpoint's closure" "${carried}" "$(policy_reads_of "${t}" closure)"
  policy_reads_none
  pause "${id}" '{"retention":"archived"}' > /dev/null
  wait_state "${id}" paused 120 || acc_fail "the inline-policy sandbox did not archive"
  resume "${id}" > /dev/null
  wait_state "${id}" running 120 || acc_fail "the inline-policy sandbox did not resume"
  resolves_both "after an archive and a resume" "${id}"
  policy_reads_none
  sleep 3
  local status
  status="$(api GET "/v1/sandboxes/${id}/usage")"
  status_is "the usage answers" 200 "${status}"
  check "the host view has used CPU and memory" \
    eval "[[ \"\$(jpy '${last}' 'd[\"host\"][\"cpu_usec\"] > 0 and d[\"host\"][\"memory_bytes\"] > 0')\" == true ]]"
  check "the network view has a start" eval "[[ \"\$(jpy '${last}' 'd[\"network\"][\"since_ms\"] > 0')\" == true ]]"
  check "the guest view has memory" eval "[[ \"\$(jpy '${last}' 'd[\"guest\"][\"mem_total_bytes\"] > 0')\" == true ]]"
  kill_sandbox "${id}" > /dev/null
}

evacuate() { # <node id> [deadline]: prints the status
  migrator POST /internal/v1/evacuations "{\"node_id\":\"$1\",\"deadline_secs\":${2:-180}}"
}

evacuation_state_is() { # <node id> <state>
  migrator GET "/internal/v1/evacuations/$1" > /dev/null
  [[ "$(field state)" == "$2" ]]
}

section_evacuation() {
  acc_note "evacuation"
  local ids=() id i k victim=-1 most=0 counts=() owners=() status paused_id=""
  for (( i = 0; i < 3; i++ )); do
    id="$(new_sandbox "$(boot_body)")" && ids+=("${id}")
  done
  (( ${#ids[@]} == 3 )) || acc_fail "evacuation: only ${#ids[@]} of 3 sandboxes were served"
  for (( k = 0; k < nodes; k++ )); do counts[k]=0; done
  for i in "${!ids[@]}"; do
    owners[i]="$(owner_index "${ids[i]}")"
    k="${owners[i]:-0}"
    counts[k]=$(( counts[k] + 1 ))
  done
  for (( k = 0; k < nodes; k++ )); do
    if (( counts[k] > most )); then most=${counts[k]}; victim=$k; fi
  done
  for i in "${!ids[@]}"; do
    if [[ "${owners[i]}" == "${victim}" ]]; then
      paused_id="${ids[i]}"
      pause "${paused_id}" '{"retention":"node_local"}' > /dev/null
      wait_state "${paused_id}" paused 60
      break
    fi
  done
  status="$(evacuate "${node_ids[victim]}")"
  status_is "evacuating a node that is not drained answers 409" 409 "${status}"
  status="$(evacuate "no-such-node")"
  status_is "evacuating an unknown node answers 404" 404 "${status}"
  status="$(mc_http "${work}/e.json" POST "${api_url}/internal/v1/evacuations" - "{\"node_id\":\"${node_ids[victim]}\",\"deadline_secs\":180}")"
  status_is "an evacuation with no credential answers 401" 401 "${status}"
  status="$(node_admin "${victim}" POST /v1/drain '{}')"
  status_is "the victim is drained" 200 "${status}"
  # The API server learns of the drain from the node's next state frame.
  if mc_until 60 eval "[[ \"\$(evacuate '${node_ids[victim]}')\" == 202 ]]"; then
    acc_pass "the evacuation is accepted once the drain is heard"
  else
    acc_fail "the evacuation was never accepted"
  fi
  migrator GET "/internal/v1/evacuations/${node_ids[victim]}" > /dev/null
  acc_expect "the evacuation runs" running "$(field state)"
  # The drain is stored, so the node comes back draining and the evacuation goes on.
  stop_control "${victim}"
  start_control "${victim}"
  local deadline state=""
  deadline=$(( $(acc_now_ms) + 300000 ))
  while (( $(acc_now_ms) < deadline )); do
    migrator GET "/internal/v1/evacuations/${node_ids[victim]}" > /dev/null
    # A read the busy cell did not answer says nothing of the evacuation.
    state="$(field state)"
    [[ -n "${state}" && "${state}" != running ]] && break
    sleep 2
  done
  acc_expect "the evacuation completes across the drained node's restart" completed "${state}"
  local started
  started="$(field started)"
  if [[ "${started}" =~ ^[0-9]+$ ]] && (( started >= most )); then acc_pass "it started ${started} moves (the node held ${most})"; else acc_fail "it started ${started} moves for ${most} sandboxes"; fi
  acc_expect "nothing remains" 0 "$(field remaining)"
  acc_expect "nothing failed" "[]" "$(field failures)"
  if [[ -n "${paused_id}" ]]; then
    acc_expect "the paused sandbox is still paused" paused "$(state_of "${paused_id}")"
    local owner
    owner="$(anchor_owner "${paused_id}")"
    if [[ -n "${owner}" && "${owner}" != "${node_ids[victim]}" ]]; then acc_pass "its anchor followed it to ${owner}"; else acc_fail "its anchor is at ${owner:-nothing}"; fi
    resume "${paused_id}" > /dev/null
    if wait_state "${paused_id}" running 120; then acc_pass "it resumes on another node"; else acc_fail "it did not resume after the evacuation"; fi
  fi
  for i in "${!ids[@]}"; do
    id="${ids[i]}"
    if [[ "${owners[i]}" == "${victim}" ]]; then
      local now
      now="$(owner_index "${id}")"
      if [[ -n "${now}" && "${now}" != "${victim}" ]] && state_is "${id}" running; then
        acc_pass "a victim sandbox runs elsewhere with its anchor following"
      else
        acc_fail "a victim sandbox is $(state_of "${id}") at node ${now:-unknown}"
      fi
    else
      acc_expect "a sandbox on another node was not touched" "${owners[i]}" "$(owner_index "${id}")"
    fi
  done
  # Started again it is a new evacuation of an empty node: the admin worker's next sweep that
  # has a fresh look at the node ends it.
  status_is "an ended evacuation is started again" 202 "$(evacuate "${node_ids[victim]}")"
  mc_until 60 evacuation_state_is "${node_ids[victim]}" completed
  acc_expect "an ended evacuation started again completes at its next sweep" completed "$(field state)"
  acc_expect "having started no move" 0 "$(field started)"
  if id="$(new_sandbox "$(boot_body)")"; then
    if [[ "$(owner_index "${id}")" != "${victim}" ]]; then acc_pass "nothing is placed on the drained node after its restart"; else acc_fail "a create was placed on the drained node"; fi
    kill_sandbox "${id}" > /dev/null
  fi
  status_is "the drained node is undrained" 200 "$(node_admin "${victim}" DELETE /v1/drain)"
  # Placement ranks nodes by the host memory each measured, and the drill's nodes share one host:
  # every other node is drained so a create can land only on the undrained one.
  for (( k = 0; k < nodes; k++ )); do
    (( k == victim )) || status_is "node ${k} is drained for the placement check" 200 "$(node_admin "$k" POST /v1/drain '{}')"
  done
  local landed=0
  deadline=$(( $(acc_now_ms) + 20000 ))
  while (( $(acc_now_ms) < deadline )); do
    if id="$(new_sandbox "$(boot_body)")"; then
      [[ "$(owner_index "${id}")" == "${victim}" ]] && landed=1
      kill_sandbox "${id}" > /dev/null
      (( landed )) && break
    fi
    sleep 2
  done
  if (( landed )); then acc_pass "an undrained node takes a create within 20 s"; else acc_fail "the undrained node took no create within 20 s"; fi
  # Every later step places on these nodes again.
  for (( k = 0; k < nodes; k++ )); do
    (( k == victim )) || status_is "node ${k} is undrained after the placement check" 200 "$(node_admin "$k" DELETE /v1/drain)"
  done
  for id in "${ids[@]}"; do kill_sandbox "${id}" > /dev/null; done
}

# ---------------------------------------------------------------------------------------------
# --toolkits: publication, mounts, exports, what outlives a pause and a move, and the refusals.

toolkit_state() { api GET "/v1/toolkits/$1" > /dev/null; field state; }
toolkit_built() { [[ "$(toolkit_state "$1")" != building ]]; }

publish_toolkit() { # <source url> [format]: a toolkit whose files are 1000:1000; prints its ID once ready
  local url="$1" format="${2:-tar}" status id
  status="$(api POST /v1/toolkits \
    "{\"source\":{\"url\":\"${url}\"},\"format\":\"${format}\",\"owner\":{\"uid\":1000,\"gid\":1000}}")"
  if [[ "${status}" != 202 ]]; then
    echo "publishing ${url} answered ${status}: $(head -c 300 "${last}")" >> "${report_dir}/toolkits.log"
    return 1
  fi
  id="$(field toolkit.toolkit_id)"
  mc_until 300 toolkit_built "${id}"
  if [[ "$(toolkit_state "${id}")" != ready ]]; then
    echo "${id} (${url}) is $(field state): $(head -c 300 "${last}")" >> "${report_dir}/toolkits.log"
    return 1
  fi
  echo "${id}"
}

export_toolkit() { # <sandbox> <toolkit> <name>: prints the status; the exports in ${last}
  api POST "/v1/sandboxes/$1/exports" "{\"toolkit\":\"$2\",\"as\":\"$3\"}"
}

# delete_toolkit <toolkit> <what>: a deletion later steps count on, since a tenant holds five
# toolkits: anything but 200 fails, saying what it was for. A toolkit that never published (an
# empty ID, already failed) is skipped.
delete_toolkit() {
  [[ -n "$1" ]] || return 0
  local status
  status="$(api DELETE "/v1/toolkits/$1")"
  [[ "${status}" == 200 ]] || acc_fail "$2: the deletion of toolkit $1 answered ${status}, not 200: $(head -c 300 "${last}")"
}

toolkit_mounts() { # <harness id> [skills id]: the create's mounts, the harness rw and the skill ro
  local out="[{\"toolkit\":\"$1\",\"path\":\"/opt/harness\",\"mode\":\"rw\"}"
  [[ -n "${2-}" ]] && out+=",{\"toolkit\":\"$2\",\"path\":\"/opt/skills\",\"mode\":\"ro\"}"
  printf '%s]' "${out}"
}

write_toolkit_probe() {
  cat > "${work}/toolkit_probe.sh" <<'SH'
fs() { awk -v p="$1" '$2 == p { t = $3 " " $4 } END { print t }' /proc/mounts; }
echo "tree=$(fs /run/agentrun-storage/toolkits)"
echo "rw=$(fs /opt/harness)"
echo "ro=$(fs /opt/skills)"
echo "exports=$(fs /mnt/exports)"
echo "tool=$(/opt/harness/bin/tool 2>&1)"
echo "script=$(/opt/skills/skill/run.sh 2>&1)"
echo "data=$(cat /opt/harness/lib/data.txt 2>&1)"
echo "foreign=$(find /opt/harness /opt/skills -mindepth 1 \( ! -user 1000 -o ! -group 1000 \) 2>/dev/null | wc -l)"
if touch /opt/skills/written 2>/dev/null; then echo "ro_write=taken"; else echo "ro_write=refused"; fi
echo "by_user=$(stat -c %u /opt/harness/by-user 2>/dev/null)"
echo "listed=$(ls /mnt/exports 2>/dev/null | tr '\n' ' ')"
SH
  cat > "${work}/toolkit_holder.py" <<'PY'
"""Holds three files open and mapped, a working directory and a listing with ten entries read;
each /tmp/holder-go-<n> asks for a round: the files read again, the listing held or finished."""
import hashlib, mmap, os, time

paths = ["/opt/harness/big.bin", "/opt/skills/skill/run.sh", "/mnt/exports/model/model.bin"]
files = [open(p, "rb") for p in paths]
maps = [mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) for f in files]
sums = [hashlib.sha256(m[:]).hexdigest() for m in maps]
os.chdir("/opt/harness/many")
entries = os.scandir(".")
listed = [next(entries).name for _ in range(10)]
out = open("/tmp/holder.out", "a", buffering=1)
out.write(f"ready listing={len(listed)}\n")
n = 0
while True:
    trigger = f"/tmp/holder-go-{n + 1}"
    if not os.path.exists(trigger):
        time.sleep(0.2)
        continue
    n += 1
    try:
        ok = all(hashlib.sha256(m[:]).hexdigest() == s for m, s in zip(maps, sums))
        for f, s in zip(files, sums):
            f.seek(0)
            ok = ok and hashlib.sha256(f.read()).hexdigest() == s
        if open(trigger).read().strip() == "finish":
            listed += [e.name for e in entries]
        cwd = len(os.listdir("."))
        out.write(f"round={n} files={'ok' if ok else 'changed'} listing={len(listed)} cwd={cwd}\n")
    except OSError as error:
        out.write(f"round={n} error={type(error).__name__}:{error}\n")
PY
}

toolkit_probe() { # <id>: the probe's key=value lines
  guest "$1" "$(cat "${work}/toolkit_probe.sh")" | tr -d '\r'
}
kv() { sed -n "s/^$1=//p" <<< "$2" | head -1; } # <key> <probe output>
like() { # <description> <regex> <actual>
  if [[ "$3" =~ $2 ]]; then acc_pass "$1 ($3)"; else acc_fail "$1: got ${3:-nothing}"; fi
}
holder_has() { [[ -n "$(guest "$1" "grep '$2' /tmp/holder.out" | tr -d '\r')" ]]; } # <id> <pattern>

holder_round() { # <id> <n> <hold|finish>: the holder's line for that round
  guest "$1" "echo $3 > /tmp/holder-go-$2" > /dev/null
  mc_until 30 holder_has "$1" "^round=$2 "
  guest "$1" "grep '^round=$2 ' /tmp/holder.out" | tr -d '\r'
}

section_toolkits() {
  acc_note "toolkits"
  local status harness skills model skilltar id out k t i kit child op restored pair
  write_toolkit_probe

  acc_note "toolkits: publication"
  # Every API server reads the allowlist with its catalog, on a period. A server that has not read
  # it refuses every source, so the refusal below shows something only once another one is taken.
  check "a source on the operator's allowlist is published" \
    mc_until 30 eval 'harness="$(publish_toolkit "$(toolkit_url harness.tar.gz)" tar.gz)"; [[ -n "${harness}" ]]'
  status="$(api POST /v1/toolkits "{\"source\":{\"url\":\"https://127.0.0.1:${toolkit_port}/model.bin\"},\"format\":\"file\"}")"
  status_is "a source off the operator's allowlist is refused" 400 "${status}"
  skills="$(publish_toolkit "$(toolkit_url skills.zip)" zip)"
  model="$(publish_toolkit "$(toolkit_url model.bin)" file)"
  skilltar="$(publish_toolkit "$(toolkit_url skill.tar)" tar)"
  for pair in "tar.gz:${harness}" "zip:${skills}" "one file:${model}" "tar:${skilltar}"; do
    if [[ -n "${pair#*:}" ]]; then
      api GET "/v1/toolkits/${pair#*:}" > /dev/null
      if [[ "$(field digest)" =~ ^sha256:[0-9a-f]{64}$ ]]; then
        acc_pass "a ${pair%%:*} toolkit publishes, ready with an image digest ($(field digest))"
      else
        acc_fail "the ${pair%%:*} toolkit is ready with no sha256 image digest: $(head -c 300 "${last}")"
      fi
    else
      acc_fail "a ${pair%%:*} toolkit did not publish: $(tail -1 "${report_dir}/toolkits.log" 2>/dev/null)"
    fi
  done
  if [[ -z "${harness}" || -z "${skills}" || -z "${model}" || -z "${skilltar}" ]]; then
    acc_fail "toolkits: the section needs all four toolkits"
    return
  fi

  acc_note "toolkits: a create that mounts two and names an export path"
  if ! id="$(new_sandbox "$(boot_body "" "" ",\"toolkits\":$(toolkit_mounts "${harness}" "${skills}"),\"exports\":\"/mnt/exports\"")")"; then
    acc_fail "a create with toolkit mounts was not served: $(head -c 300 "${last}")"
    return
  fi
  out="$(toolkit_probe "${id}")"
  like "the guest sees the toolkit tree over NFS" '^nfs' "$(kv tree "${out}")"
  like "the rw mount is an overlay" '^overlay ' "$(kv rw "${out}")"
  like "the export path holds a read-only tmpfs placeholder" '^tmpfs ro(,|$)' "$(kv exports "${out}")"
  acc_expect "the guest runs the harness's tool" "harness tool ran" "$(kv tool "${out}")"
  acc_expect "the guest runs the zip's script, its mode kept" "skill ran" "$(kv script "${out}")"
  acc_expect "every file is 1000:1000" 0 "$(kv foreign "${out}")"
  acc_expect "a write to the ro mount fails" refused "$(kv ro_write "${out}")"
  out="$(guest "${id}" 'echo changed > /opt/harness/lib/data.txt && rm /opt/harness/many/f0.txt && mkdir /opt/harness/made &&
    [ "$(cat /opt/harness/lib/data.txt)" = changed ] && [ ! -e /opt/harness/many/f0.txt ] && [ -d /opt/harness/made ] && echo taken' | tr -d '\r')"
  acc_expect "the rw mount takes a change, a deletion and a mkdir" taken "${out}"
  # The agent runs a command as a user the image lists, and a root image may list no uid 1000.
  guest "${id}" 'grep -q "^[^:]*:[^:]*:1000:" /etc/passwd || echo "drill:x:1000:1000::/:/bin/sh" >> /etc/passwd' > /dev/null
  out="$(guest_as "${id}" 1000 'touch /opt/harness/by-user && stat -c %u /opt/harness/by-user' | tr -d '\r')"
  acc_expect "uid 1000 creates a file at the rw mount's top" 1000 "${out}"

  acc_note "toolkits: exports"
  status="$(export_toolkit "${id}" "${model}" model)"
  status_is "an export of one file answers 200" 200 "${status}"
  status="$(export_toolkit "${id}" "${skilltar}" skill)"
  status_is "an export of a tar answers 200" 200 "${status}"
  local listing again
  api GET "/v1/sandboxes/${id}/exports" > /dev/null
  listing="$(jpy "${last}" 'sorted(e["name"] for e in d["exports"])')"
  acc_expect "the listing shows both" '["model", "skill"]' "${listing}"
  listing="$(jpy "${last}" 'd["exports"]')"
  status="$(export_toolkit "${id}" "${model}" model)"
  again="$(jpy "${last}" 'd["exports"]')"
  if [[ "${status}" == 200 && "${again}" == "${listing}" ]]; then
    acc_pass "the same export again answers the same"
  else
    acc_fail "the same export again answered ${status}: $(head -c 300 "${last}")"
  fi
  status="$(export_toolkit "${id}" "${model}" model-again)"
  status_is "the same toolkit under another name answers 409" 409 "${status}"
  out="$(guest "${id}" 'if touch /mnt/exports/model/written 2>/dev/null; then echo taken; else echo refused; fi' | tr -d '\r')"
  acc_expect "a write to an export fails" refused "${out}"

  acc_note "toolkits: what outlives a pause and a move"
  guest_put "${id}" /tmp/holder.py "${work}/toolkit_holder.py" > /dev/null
  guest "${id}" 'rm -f /tmp/holder.out /tmp/holder-go-*; nohup python3 /tmp/holder.py > /tmp/holder.log 2>&1 < /dev/null &' > /dev/null
  if ! mc_until 30 holder_has "${id}" '^ready'; then
    acc_fail "the holder did not start: $(guest "${id}" 'cat /tmp/holder.log' | tr '\r\n' '  ')"
  fi
  pause "${id}" '{"retention":"node_local"}' > /dev/null
  wait_state "${id}" paused 60 || acc_fail "the toolkit guest did not pause"
  resume "${id}" > /dev/null
  wait_state "${id}" running 60 || acc_fail "the toolkit guest did not resume"
  acc_expect "after a node-local pause the holder reads everything" "round=1 files=ok listing=10 cwd=299" \
    "$(holder_round "${id}" 1 hold)"
  k="$(owner_index "${id}")"; k="${k:-0}"
  t="$(next_node "${k}")"
  read -r status _ <<< "$(move "${id}" "${t}")"
  acc_expect "the toolkit guest moves to another node" completed "${status}"
  # A call to the target's export server, and through the rw overlay.
  acc_note "MEASURE toolkits: the first read of an untouched file after the move took $(handoff_touch_ms "${id}" /opt/harness/many/f150.txt) ms"
  acc_note "MEASURE toolkits: the first read of an untouched export file after the move took $(handoff_touch_ms "${id}" /mnt/exports/skill/d5/f55.bin) ms"
  # The move falls between the listing's first entries and its last.
  acc_expect "after the move the holder reads everything and finishes the listing" "round=2 files=ok listing=299 cwd=299" \
    "$(holder_round "${id}" 2 finish)"
  acc_expect "the guest's kernel logged no changed file ID or stale handle" 0 \
    "$(guest "${id}" "dmesg | grep -ciE 'fileid changed|stale file handle'" | tr -d '\r')"

  acc_note "toolkits: the node's egress workers killed"
  local workers
  k="$(owner_index "${id}")"; k="${k:-0}"
  workers="$(ps -eo pid=,args= | grep -F 'agentrund egress' | grep -F "$(node_run "${k}")" | grep -v grep | awk '{ print $1 }' | tr '\n' ' ')"
  if [[ -n "${workers// /}" ]]; then
    # shellcheck disable=SC2086
    kill -KILL ${workers} 2>/dev/null
    acc_note "SIGKILLed $(node_stem "${k}")'s egress workers: ${workers}"
  else
    acc_fail "no egress worker of $(node_stem "${k}") was found to kill"
  fi
  sleep 3
  acc_expect "3 s after the egress workers died the holder reads everything" "round=3 files=ok listing=299 cwd=299" \
    "$(holder_round "${id}" 3 hold)"

  acc_note "toolkits: a fork's child"
  status="$(api POST "/v1/sandboxes/${id}:fork" '{"count":1}')"
  status_is "the fork is accepted" 202 "${status}"
  op="$(field operation_id)"
  acc_expect "the fork succeeds" succeeded "$(operation_wait "${op}" 300)"
  child="$(jv "${last}" result.sandbox_ids.0)"
  if [[ -n "${child}" ]]; then
    out="$(guest "${child}" 'echo "data=$(cat /opt/harness/lib/data.txt)"; echo "script=$(/opt/skills/skill/run.sh)"; test -f /mnt/exports/model/model.bin && echo export=read' | tr -d '\r')"
    acc_expect "the child reads the rw change" changed "$(kv data "${out}")"
    acc_expect "the child reads the ro mount" "skill ran" "$(kv script "${out}")"
    acc_expect "the child reads the export" read "$(kv export "${out}")"
    kill_sandbox "${child}" > /dev/null
  else
    acc_fail "the fork's operation names no child: $(head -c 300 "${last}")"
  fi

  acc_note "toolkits: a pause to the disk alone and a cold boot"
  status="$(pause "${id}" '{"kind":"filesystem_only","retention":"node_local"}')"
  status_is "a pause to the disk alone answers" 200 "${status}"
  wait_state "${id}" paused 120 || acc_fail "the toolkit guest did not pause to its disk"
  status="$(resume "${id}")"
  status_is "the cold boot answers" 200 "${status}"
  wait_state "${id}" running 120 || acc_fail "the toolkit guest did not boot again"
  out="$(toolkit_probe "${id}")"
  like "after a cold boot the toolkit tree is mounted" '^nfs' "$(kv tree "${out}")"
  like "after a cold boot the rw mount is an overlay" '^overlay ' "$(kv rw "${out}")"
  acc_expect "after a cold boot the rw change is there" changed "$(kv data "${out}")"
  acc_expect "after a cold boot the owner's file is there" 1000 "$(kv by_user "${out}")"
  acc_expect "after a cold boot both exports are there" "model skill " "$(kv listed "${out}")"

  acc_note "toolkits: refusals"
  status="$(api POST "/v1/sandboxes/${id}:template" "{\"name\":\"toolkit-guest\",\"origin\":\"${origin_id}\"}")"
  if [[ "${status}" =~ ^4[0-9][0-9]$ ]]; then
    acc_pass "a template publication of a sandbox with toolkits is refused (${status} $(field code))"
  elif [[ "${status}" == 202 ]] && [[ "$(operation_wait "$(field operation_id)" 300)" == failed ]]; then
    acc_pass "a template publication of a sandbox with toolkits fails"
  else
    acc_fail "a template publication of a sandbox with toolkits answered ${status}"
  fi
  status="$(api DELETE "/v1/toolkits/${skills}")"
  status_is "a toolkit a running sandbox mounts is deleted" 200 "${status}"
  acc_expect "the sandbox still reads it" "skill ran" "$(guest "${id}" /opt/skills/skill/run.sh | tr -d '\r')"
  sleep 6
  status="$(create "$(boot_body "" "" ",\"toolkits\":[{\"toolkit\":\"${skills}\",\"path\":\"/opt/skills\",\"mode\":\"ro\"}]")")"
  status_is "six seconds later a create naming it is refused" 404 "${status}"
  status="$(create "$(boot_body "" "" ",\"toolkits\":[{\"toolkit\":\"${harness}\",\"path\":\"/opt/a\"},{\"toolkit\":\"${harness}\",\"path\":\"/opt/b\"}]")")"
  status_is "one toolkit mounted twice is refused" 400 "${status}"
  status="$(create "$(boot_body "" "" ",\"toolkits\":$(toolkit_mounts "${harness}"),\"exports\":\"/opt/harness/exports\"")")"
  status_is "an export path nested under a mount is refused" 400 "${status}"

  acc_note "toolkits: a restore of the startup snapshot"
  if restored="$(new_sandbox "$(restore_body ",\"toolkits\":$(toolkit_mounts "${harness}"),\"exports\":\"/mnt/exports\"")")"; then
    acc_expect "a restore mounts the harness as published" "harness data" \
      "$(guest "${restored}" 'cat /opt/harness/lib/data.txt' | tr -d '\r')"
    acc_note "toolkits: the 17th export"
    # A tenant holds five toolkits, and a deletion keeps the image for the sandbox: each kit is
    # deleted once exported.
    for (( i = 0; i <= 16; i++ )); do
      if ! kit="$(publish_toolkit "$(toolkit_url "kit-${i}.tar")" tar)"; then
        acc_fail "kit-${i} did not publish: $(tail -1 "${report_dir}/toolkits.log" 2>/dev/null)"
        break
      fi
      status="$(export_toolkit "${restored}" "${kit}" "kit-${i}")"
      if (( i < 16 )); then
        [[ "${status}" == 200 ]] || acc_fail "export ${i} answered ${status}: $(head -c 300 "${last}")"
      else
        status_is "the 17th export is refused" 409 "${status}"
      fi
      delete_toolkit "${kit}" "kit-${i}, deleted once exported"
    done
    acc_expect "the guest lists 16 exports" 16 "$(guest "${restored}" 'ls /mnt/exports | wc -l' | tr -d '\r ')"
    kill_sandbox "${restored}" > /dev/null
  else
    acc_fail "a restore with a toolkit mount was not served: $(head -c 300 "${last}")"
  fi
  kill_sandbox "${id}" > /dev/null
  for kit in "${harness}" "${model}" "${skilltar}"; do delete_toolkit "${kit}" "the toolkits section's end"; done
}

# ---------------------------------------------------------------------------------------------
# --toolkit-measure: what toolkits cost, as notes.

bench_population() { # <label> <level> [flags...]: one agentrun-bench population of 20, noted
  local label="$1" level="$2" out="${report_dir}/bench-${1}.json" status
  shift 2
  "${bin}/agentrun-bench" --level "${level}" --endpoint "${api_url}" --token-file "${secrets}/tenant-token" \
    --template acceptance --vcpus "${default_vcpus}" --mem-mib "${default_mem_mib}" --samples 20 --warmup 2 \
    --output "${out}" "$@" 2>> "${report_dir}/bench.log"
  status=$?
  acc_note "MEASURE toolkit measure: ${label} (exit ${status}): $(python3 - "${out}" <<'PY' 2>/dev/null
import json, sys
d = json.load(open(sys.argv[1]))
print("; ".join("%s p50 %.1f ms p90 %.1f ms of %d" % (k, v["p50_us"] / 1000, v["p90_us"] / 1000, v["count"])
                for k, v in d["populations"].items()))
PY
)"
}

egress_footprint() { # the node's egress workers: count, summed RSS and descriptors
  local pid rss=0 fds=0 n=0 kb
  for pid in $(ps -eo pid=,args= | grep -F 'agentrund egress' | grep -F "${mount_dir}" | grep -v grep | awk '{ print $1 }'); do
    kb="$(awk '/^VmRSS:/ { print $2 }' "/proc/${pid}/status" 2>/dev/null)"
    rss=$(( rss + ${kb:-0} ))
    fds=$(( fds + $(find "/proc/${pid}/fd" -mindepth 1 -maxdepth 1 2>/dev/null | wc -l) ))
    n=$(( n + 1 ))
  done
  echo "${n} worker(s), RSS ${rss} kB, ${fds} descriptors"
}

section_toolkit_measure() {
  acc_note "the toolkit measure"
  local skill harness id status began k file ids=() i
  bench_population take warm
  bench_population snapshot snapshot
  local files=()
  for (( k = 0; k < nodes; k++ )); do
    node_up "$k" || continue
    file="${work}/measure-${k}.prom"
    node_metrics "$k" "${file}" > /dev/null
    files+=("${file}")
  done
  # The guest's own mounts of its toolkits, and with them its live and placeholder mounts.
  acc_note "MEASURE toolkit measure: $(python3 - "${files[@]}" <<'PY'
import re, sys
def phase(name):
    total, count = 0.0, 0
    for path in sys.argv[1:]:
        for line in open(path):
            m = re.match(r'agentrun_phase_duration_seconds_(sum|count)\{[^}]*phase="%s"[^}]*\}\s+(\S+)' % name, line)
            if m and m.group(1) == "sum":
                total += float(m.group(2))
            elif m:
                count += int(float(m.group(2)))
    return "%s averages %.1f ms over %d" % (name, total * 1000 / count, count) if count else "%s was never recorded" % name


print("; ".join(phase(name) for name in ("network_served", "toolkit_mount_guest", "live_mount_acquire", "live_mount_guest")))
PY
)"

  skill="$(publish_toolkit "$(toolkit_url skill.tar)" tar)" || { acc_fail "the measured toolkit did not publish"; return; }
  harness="$(publish_toolkit "$(toolkit_url harness.tar.gz)" tar.gz)" || { acc_fail "the exported toolkit did not publish"; return; }
  bench_population take-toolkit warm --toolkit-mounts "${skill}:/opt/skill:ro" --export-path /mnt/exports
  bench_population snapshot-toolkit snapshot --toolkit-mounts "${skill}:/opt/skill:ro" --export-path /mnt/exports
  if id="$(new_sandbox "$(boot_body "" "" ",\"toolkits\":[{\"toolkit\":\"${skill}\",\"path\":\"/opt/skill\",\"mode\":\"ro\"}],\"exports\":\"/mnt/exports\"")")"; then
    began="$(acc_now_ms)"
    status="$(export_toolkit "${id}" "${harness}" harness)"
    acc_note "MEASURE toolkit measure: an export call answered ${status} in $(( $(acc_now_ms) - began )) ms"
    began="$(acc_now_ms)"
    status="$(export_toolkit "${id}" "${harness}" harness)"
    acc_note "MEASURE toolkit measure: the same export again answered ${status} in $(( $(acc_now_ms) - began )) ms"
    guest_put "${id}" /root/toolkit-guest-measure.py scripts/toolkit-guest-measure.py > /dev/null
    guest "${id}" 'python3 /root/toolkit-guest-measure.py --toolkit /opt/skill --export /mnt/exports' | tr -d '\r' \
      > "${report_dir}/toolkit-guest-measure.json"
    acc_note "MEASURE toolkit measure: in the guest $(python3 - "${report_dir}/toolkit-guest-measure.json" <<'PY' 2>/dev/null
import json, sys
d = json.load(open(sys.argv[1]))
loads = "; ".join("%s %d files %.3f s" % (l["name"], l["files"], l["secs"]) for l in d["loads"])
nfs = "; ".join("%s %s x%d rtt %.2f ms exe %.2f ms" % (mount, op, v["count"], v["mean_rtt_ms"], v["mean_execute_ms"])
                for mount, ops in d["nfs"].items() for op, v in ops.items())
m = d["mounts"]
print("%s; NFS %s; mount(2) medians nfs %s ms bind %s ms overlay %s ms" % (loads, nfs, m["nfs_ms"], m["bind_ms"], m["overlay_ms"]))
PY
) (toolkit-guest-measure.json)"
    kill_sandbox "${id}" > /dev/null
  else
    acc_fail "the measured guest was not served: $(head -c 300 "${last}")"
  fi

  acc_note "MEASURE toolkit measure: egress workers with no sandbox of the drill: $(egress_footprint)"
  for (( i = 0; i < 8; i++ )); do id="$(new_sandbox "$(boot_body)")" && ids+=("${id}"); done
  acc_note "MEASURE toolkit measure: egress workers with ${#ids[@]} plain sandboxes: $(egress_footprint)"
  for (( i = 0; i < 8; i++ )); do
    id="$(new_sandbox "$(boot_body "" "" ",\"toolkits\":[{\"toolkit\":\"${skill}\",\"path\":\"/opt/skill\",\"mode\":\"ro\"}]")")" && ids+=("${id}")
  done
  acc_note "MEASURE toolkit measure: egress workers with ${#ids[@]} sandboxes, eight of them mounting: $(egress_footprint)"
  for id in "${ids[@]}"; do kill_sandbox "${id}" > /dev/null; done
  for id in "${skill}" "${harness}"; do delete_toolkit "${id}" "the toolkit measure's end"; done
}

# ---------------------------------------------------------------------------------------------
# Archives, anchors and resends: what the races and the store drill share.

replica_url() { if [[ "$1" == 2 ]]; then echo "${api2_url}"; else echo "${api_url}"; fi; }

life_retried() { # <replica 1|2> <out> <method> <path> [body]: prints the last status
  # One request, resent under its own key while the answer is 000/502/503/504. A replica that went
  # away answers nothing, so each resend goes to the other replica when there are two.
  local replica="$1" out="$2" method="$3" path="$4" body="${5-}" key status deadline
  key="life-$(acc_now_ms)-${RANDOM}${RANDOM}"
  deadline=$(( $(acc_now_ms) + ${LIFE_SECS:-180} * 1000 ))
  while true; do
    status="$(MC_KEY="${key}" mc_http "${out}" "${method}" "$(replica_url "${replica}")${path}" \
      "${secrets}/tenant-token" "${body}")"
    [[ "${status}" =~ ^(000|502|503|504)$ ]] || break
    (( $(acc_now_ms) >= deadline )) && break
    (( api_replicas )) && replica=$(( 3 - replica ))
    sleep 0.5
  done
  echo "${status}"
}

anchor_state_is() { anchor "$1" > /dev/null; [[ "$(jv "${last}" state)" == "$2" ]]; }
anchor_summary() { # <id>: "<state> <tenancy>"
  anchor "$1" > /dev/null
  echo "$(jv "${last}" state) $(jv "${last}" tenancy)"
}
running_on_one() { [[ "$(nodes_running "$1")" == 1 ]]; }
running_on_none() { [[ "$(nodes_running "$1")" == 0 ]]; }
running_count_is() { [[ "$(running_count)" == "$1" ]]; }

archived_sandbox() { # prints the ID of a fresh sandbox whose archive committed
  local id
  id="$(new_sandbox "$(boot_body)")" || return 1
  pause "${id}" '{"retention":"archived"}' > /dev/null
  if ! mc_until 120 anchor_state_is "${id}" archived; then
    echo "the archive of ${id} did not commit" >> "${report_dir}/creates.log"
    return 1
  fi
  echo "${id}"
}

write_anchor_watcher() {
  cat > "${work}/anchor_watcher.py" <<'PY'
"""Polls a sandbox's anchor every 20 ms and SIGKILLs processes the instant it names a node.

Each pair is <node id>=<pid>,<pid>: the processes of the node the anchor names; the node id `*`
names processes killed whichever node the anchor names. STORE_TLS=<ca>,<certificate>,<key> is the
identity it shows a store that takes mutual TLS."""
import json, os, signal, ssl, sys, time, urllib.request

store, token_file, sandbox, ready = sys.argv[1:5]
pairs = dict(p.split("=", 1) for p in sys.argv[5:])
token = open(token_file).read().strip()
context = None
if os.environ.get("STORE_TLS"):
    ca, certificate, key = os.environ["STORE_TLS"].split(",")
    context = ssl.create_default_context(cafile=ca)
    context.load_cert_chain(certificate, key)


def read():
    request = urllib.request.Request(f"{store}/internal/v1/anchors/{sandbox}")
    request.add_header("Authorization", f"Bearer {token}")
    try:
        with urllib.request.urlopen(request, timeout=2, context=context) as answer:
            return json.loads(answer.read())
    except Exception:
        return None


def named(value):
    if isinstance(value, dict):
        for v in value.values():
            yield from named(v)
    elif isinstance(value, list):
        for v in value:
            yield from named(v)
    elif isinstance(value, str) and value in pairs:
        yield value


baseline = read()
open(ready, "w").close()
deadline = time.time() + 180
while time.time() < deadline:
    doc = read()
    if doc is not None and doc != baseline:
        nodes = [n for part in ("owner", "pending") for n in named(doc.get(part))]
        if nodes:
            victims = pairs.get("*") or pairs[nodes[0]]
            for pid in victims.split(","):
                if pid.isdigit():
                    try:
                        os.kill(int(pid), signal.SIGKILL)
                    except OSError:
                        pass
            print(f"killed {nodes[0]} {time.time():.3f}", flush=True)
            sys.exit(0)
    time.sleep(0.02)
print("the anchor named no node", flush=True)
sys.exit(1)
PY
}

# ---------------------------------------------------------------------------------------------
# --lifecycle-drills: races across two replicas and two nodes.

race_kill_at_anchor() { # <label> <node|api-server>: an archived resume whose target is killed
  local label="$1" what="$2" id k status victim ready watcher pairs=()
  if ! id="$(archived_sandbox)"; then
    acc_fail "${label}: no sandbox archived: $(tail -1 "${report_dir}/creates.log" 2>/dev/null)"
    return
  fi
  for (( k = 0; k < nodes; k++ )); do
    if [[ "${what}" == node ]]; then
      pairs+=("${node_ids[k]}=$(pid_of "$(node_stem "$k")"),$(pid_of "$(node_stem "$k")-remote")")
    else
      pairs+=("${node_ids[k]}=")
    fi
  done
  # The replica the resume goes to first is the one that writes the anchor.
  [[ "${what}" == node ]] || pairs+=("*=$(pid_of api-server)")
  write_anchor_watcher
  ready="${work}/anchor-watcher.ready"
  rm -f "${ready}"
  STORE_TLS="$( (( tls )) && echo "${certs}/ca.crt,${certs}/drill.crt,${certs}/drill.key" )" \
    python3 "${work}/anchor_watcher.py" "${store_url}" "${secrets}/store-token" "${id}" "${ready}" "${pairs[@]}" \
    > "${work}/anchor-watcher.out" 2>> "${report_dir}/anchor-watcher.log" &
  watcher=$!
  mc_until_fast 10 test -f "${ready}"
  status="$(life_retried 1 "${work}/race.json" POST "/v1/sandboxes/${id}:resume" '{}')"
  if wait "${watcher}"; then
    victim="$(awk '{ print $2 }' "${work}/anchor-watcher.out")"
    acc_note "${label}: the ${what} was killed the instant the anchor named ${victim}"
  else
    acc_fail "${label}: the anchor named no node while the resume ran"
  fi
  status_is "${label}: the retried resume answers 200" 200 "${status}"
  mc_until 60 running_on_one "${id}"
  acc_expect "${label}: one node runs it" 1 "$(nodes_running "${id}")"
  # The tenancy goes up with each node that the sandbox was given to: the killed one, then the next.
  local tenancy=1
  [[ "${what}" == node ]] && tenancy=2
  acc_expect "${label}: its anchor is active at tenancy ${tenancy}" "active ${tenancy}" "$(anchor_summary "${id}")"
  if [[ "${what}" == node ]]; then
    k="$(node_index_of_id "${victim:-}")"
    if [[ -n "${k}" ]]; then
      # Its remote process was killed too, and what that served ended with it.
      start_remote "$k"
      start_control "$k"
    fi
  else
    start_api 1
  fi
  kill_sandbox "${id}" > /dev/null
}

section_lifecycle_races() {
  acc_note "lifecycle races: two replicas, ${nodes} nodes"
  local id status a b pid_a pid_b before answered resumer creator k

  acc_note "two resumes of one archive, one on each replica at once"
  if id="$(archived_sandbox)"; then
    life_retried 1 "${work}/race-1.json" POST "/v1/sandboxes/${id}:resume" '{}' > "${work}/race-1.status" &
    pid_a=$!
    life_retried 2 "${work}/race-2.json" POST "/v1/sandboxes/${id}:resume" '{}' > "${work}/race-2.status" &
    pid_b=$!
    wait "${pid_a}" "${pid_b}"
    a="$(cat "${work}/race-1.status")"
    b="$(cat "${work}/race-2.status")"
    if [[ "${a}" == 200 || "${b}" == 200 ]]; then
      acc_pass "one of two resumes at once answers 200 (${a} ${b})"
    else
      acc_fail "neither of two resumes at once answered 200 (${a} ${b})"
    fi
    mc_until 60 running_on_one "${id}"
    acc_expect "exactly one node runs it" 1 "$(nodes_running "${id}")"
    acc_expect "its anchor is active at tenancy 1" "active 1" "$(anchor_summary "${id}")"
    kill_sandbox "${id}" > /dev/null
  else
    acc_fail "two resumes at once: no sandbox archived"
  fi

  acc_note "an archived pause and a kill right after"
  if id="$(new_sandbox "$(boot_body)")"; then
    pause "${id}" '{"retention":"archived"}' > /dev/null
    status="$(life_retried 1 "${work}/life.json" DELETE "/v1/sandboxes/${id}")"
    status_is "a kill right after an archived pause answers 200" 200 "${status}"
    status="$(sandbox_get "${id}")"
    status_is "the public read of the killed sandbox answers 410" 410 "${status}"
    status="$(resume "${id}")"
    status_is "a resume of it answers 410" 410 "${status}"
    if mc_until 30 running_on_none "${id}"; then acc_pass "nothing runs it"; else acc_fail "$(nodes_running "${id}") node(s) run a killed sandbox"; fi
  else
    acc_fail "an archived pause and a kill: the create was not served"
  fi

  acc_note "a kill while a restore on the other replica is pending"
  if id="$(archived_sandbox)"; then
    life_retried 2 "${work}/restore.json" POST "/v1/sandboxes/${id}:resume" '{}' > "${work}/restore.status" &
    resumer=$!
    # Well inside the restore, which reads the archive back before the guest runs.
    sleep 0.2
    status="$(life_retried 1 "${work}/life.json" DELETE "/v1/sandboxes/${id}")"
    wait "${resumer}"
    status_is "a kill while a restore is pending answers 200" 200 "${status}"
    acc_note "the pending restore answered $(cat "${work}/restore.status")"
    status="$(sandbox_get "${id}")"
    status_is "the public read answers 410" 410 "${status}"
    acc_expect "its anchor is the tombstone" deleted "$(anchor "${id}" > /dev/null; field state)"
    if mc_until 30 running_on_none "${id}"; then acc_pass "nothing runs it within 30 s"; else acc_fail "$(nodes_running "${id}") node(s) run it 30 s after the kill"; fi
  else
    acc_fail "a kill while a restore is pending: no sandbox archived"
  fi

  race_kill_at_anchor "a resume whose target node is killed" node
  race_kill_at_anchor "a resume whose API server is killed" api-server

  acc_note "an archived sandbox in the list"
  if id="$(archived_sandbox)"; then
    api GET "/v1/sandboxes?limit=1000" > /dev/null
    # An archived sandbox is paused, marked archived.
    acc_expect "the list names it paused and archived" "paused true" \
      "$(jpy "${last}" "[s['state'] + ' ' + str(s.get('archived')).lower() for s in d['sandboxes'] if s['sandbox_id'] == '${id}'][0]")"
    acc_expect "the list read every anchor" false "$(field anchors_unread)"
    stop_store
    status="$(api GET "/v1/sandboxes?limit=1000")"
    status_is "with the store stopped the list still answers" 200 "${status}"
    acc_expect "it says it read no anchor" true "$(field anchors_unread)"
    start_store
    kill_sandbox "${id}" > /dev/null
  else
    acc_fail "an archived sandbox in the list: no sandbox archived"
  fi

  acc_note "a create whose caller gives up after 0.05 s"
  before="$(running_count)"
  status="$(MC_TIMEOUT=0.05 create "$(boot_body)" "${work}/gave-up.json")"
  answered=0
  [[ "${status}" == 201 ]] && answered=1
  # A create is not idempotent: every attempt has an ID of its own, and one whose caller left ends
  # at its node. Long enough for the create to land and end before the count is believed.
  sleep 20
  mc_until 120 running_count_is $(( before + answered ))
  sleep 10
  acc_expect "the running count ends at ${before} + ${answered} (the create answered ${status})" \
    $(( before + answered )) "$(running_count)"
  (( answered )) && kill_sandbox "$(jv "${work}/gave-up.json" sandbox_id)" > /dev/null

  acc_note "a create across a restart of every node's control process"
  before="$(running_count)"
  create "$(boot_body)" "${work}/across.json" > "${work}/across.status" &
  creator=$!
  sleep 0.3
  for (( k = 0; k < nodes; k++ )); do stop_control "$k"; done
  for (( k = 0; k < nodes; k++ )); do start_control "$k"; done
  wait "${creator}"
  status="$(cat "${work}/across.status")"
  answered=0
  [[ "${status}" == 201 ]] && answered=1
  mc_until 120 running_count_is $(( before + answered ))
  acc_expect "the running count is ${before} + ${answered} (the create answered ${status})" \
    $(( before + answered )) "$(running_count)"
  if (( answered )); then
    id="$(jv "${work}/across.json" sandbox_id)"
    mc_until 60 running_on_one "${id}"
    acc_expect "one node runs the answered create" 1 "$(nodes_running "${id}")"
    kill_sandbox "${id}" > /dev/null
  fi
}

# ---------------------------------------------------------------------------------------------
# --store-drill: the database stops, a store replica dies in a burst, the database fails over.

pg_run() { # <what> <command>: one of the operator's PostgreSQL commands
  if bash -c "$2" >> "${report_dir}/postgres-commands.log" 2>&1; then
    acc_note "${1}"
    return 0
  fi
  acc_fail "${1}: the command failed: $(tail -2 "${report_dir}/postgres-commands.log" | tr '\n' ' ')"
  return 1
}

store_read_status() { registry_snapshot; }
store_refuses_retryably() {
  [[ "$(store_read_status)" == 503 ]] \
    && [[ "$(jpy "${last}" 'd.get("retryable", (d.get("error") or {}).get("retryable")) if isinstance(d, dict) else None')" == true ]]
}
store_reads() { [[ "$(store_read_status)" == 200 ]]; }

store_replica_calls() { # <a|b>: the store calls that replica ran since it started
  local port="${store_a_port}" file="${work}/store-$1.prom"
  [[ "$1" == b ]] && port="${store_b_port}"
  mc_http "${file}" GET "${store_url%%://*}://127.0.0.1:${port}/internal/v1/metrics" "${secrets}/store-scraper-token" > /dev/null
  metric_value "${file}" agentrun_control_store_calls_total
}
both_stores_served() { # both replicas carry the cell, or the drill tests one of them
  local which count
  for which in a b; do
    count="$(store_replica_calls "${which}")"
    if [[ "${count}" =~ ^[0-9]+$ ]] && (( count > 0 )); then
      acc_pass "store-${which} ran ${count} store calls"
    else
      acc_fail "store-${which} ran no store call: its peer carried the whole cell (${count:-no answer})"
    fi
  done
}
start_store_replica() { # <a|b>: one store replica again, behind the TCP proxy
  local which="$1" port="${store_a_port}" args=()
  [[ "${which}" == b ]] && port="${store_b_port}"
  mapfile -t args < <(store_args "${port}")
  acc_start "store-${which}" "${report_dir}/store-${which}.log" env RUST_LOG=agentrun=info,warn \
    "${bin}/agentrun-store" "${args[@]}"
  acc_wait_port "${port}" "store-${which}" 120 || acc_fail "store-${which} did not listen again"
}

section_store_drill() {
  acc_note "the store drill: PostgreSQL, two store replicas behind the TCP proxy"
  local running fresh status ids=() resumes=() kills=() pids=() i id

  acc_note "the database stops"
  running="$(new_sandbox "$(boot_body)")" || acc_fail "the store drill's first create was not served"
  if pg_run "the database is stopped" "${pg_stop}"; then
    if mc_until 60 store_refuses_retryably; then
      acc_pass "a store read answers a retryable 503"
    else
      acc_fail "a store read with the database down answers $(store_read_status): $(head -c 300 "${last}")"
    fi
    if [[ -n "${running}" ]]; then
      acc_expect "a running sandbox runs on" alive "$(guest "${running}" 'echo alive' | tr -d '\r')"
    fi
    if fresh="$(new_sandbox "$(boot_body)")"; then
      acc_pass "a create goes on with the database down"
      # It never moved, so its node's word ends it.
      status="$(kill_sandbox "${fresh}")"
      status_is "a kill of a sandbox that never moved answers 200" 200 "${status}"
      status="$(sandbox_get "${fresh}")"
      status_is "it reads 410" 410 "${status}"
    else
      acc_fail "no create is served with the database down: $(head -c 300 "${last}")"
    fi
  fi
  pg_run "the database is started" "${pg_start}"
  if mc_until 120 store_reads; then acc_pass "the store answers within 120 s of the database's start"; else acc_fail "the store does not answer 120 s after the database started"; fi
  if [[ -n "${running}" ]]; then
    pause "${running}" '{"retention":"archived"}' > /dev/null
    if mc_until 120 anchor_state_is "${running}" archived; then acc_pass "an archive commits"; else acc_fail "no archive commits after the database came back"; fi
    kill_sandbox "${running}" > /dev/null
  fi

  acc_note "a store replica is killed 0.2 s into a burst of resumes and kills"
  for (( i = 0; i < 6; i++ )); do
    id="$(archived_sandbox)" && ids+=("${id}")
  done
  # Before the kill: a replica that starts again counts from zero.
  both_stores_served
  if (( ${#ids[@]} == 6 )); then
    resumes=("${ids[@]:0:3}")
    kills=("${ids[@]:3:3}")
    for i in 0 1 2; do
      life_retried 1 "${work}/burst-resume-${i}.json" POST "/v1/sandboxes/${resumes[i]}:resume" '{}' \
        > "${work}/burst-resume-${i}.status" &
      pids+=($!)
      life_retried 1 "${work}/burst-kill-${i}.json" DELETE "/v1/sandboxes/${kills[i]}" > "${work}/burst-kill-${i}.status" &
      pids+=($!)
    done
    sleep 0.2
    # The proxy hands connections out in turn: store-a carries about half of the burst.
    kill -KILL "$(pid_of store-a)" 2>/dev/null
    wait "${pids[@]}"
    for i in 0 1 2; do
      status_is "a resume in the burst answers 200" 200 "$(cat "${work}/burst-resume-${i}.status")"
      # Applied once: a resume applied twice would have moved it twice.
      mc_until 60 running_on_one "${resumes[i]}"
      acc_expect "it is active at tenancy 1" "active 1" "$(anchor_summary "${resumes[i]}")"
      status_is "a kill in the burst answers 200" 200 "$(cat "${work}/burst-kill-${i}.status")"
      acc_expect "its anchor is deleted" deleted "$(anchor "${kills[i]}" > /dev/null; field state)"
    done
    if store_reads; then acc_pass "the surviving store replica serves"; else acc_fail "the surviving store replica answers $(store_read_status)"; fi
    for id in "${resumes[@]}"; do kill_sandbox "${id}" > /dev/null; done
  else
    acc_fail "the burst: only ${#ids[@]} of 6 sandboxes archived"
    for id in "${ids[@]}"; do kill_sandbox "${id}" > /dev/null; done
  fi
  acc_alive store-a || start_store_replica a

  acc_note "a failover right after a tombstone commits"
  if [[ -z "${pg_failover}" ]]; then
    acc_skip "a failover right after a tombstone: no --postgres-failover command"
    return
  fi
  # Only an anchored sandbox leaves a tombstone: one that archived.
  if id="$(archived_sandbox)"; then
    status="$(kill_sandbox "${id}")"
    status_is "the kill answers 200" 200 "${status}"
    acc_expect "the tombstone committed" deleted "$(anchor "${id}" > /dev/null; field state)"
    pg_run "the database fails over" "${pg_failover}"
    if mc_until 120 store_reads; then acc_pass "the store answers within 120 s of the failover"; else acc_fail "the store does not answer 120 s after the failover"; fi
    acc_expect "the tombstone survives the failover" deleted "$(anchor "${id}" > /dev/null; field state)"
    status="$(sandbox_get "${id}")"
    status_is "the sandbox stays 410" 410 "${status}"
  else
    acc_fail "the failover: no sandbox archived"
  fi
}

# ---------------------------------------------------------------------------------------------
# --replicas: a second replica on its local bucket and its boot snapshot, bearer rotation,
# tenants appended, the admin worker across Redis, and a reset from scratch.

api_log_count() { # <replica> <fixed text>: how many lines of the replica's log hold it
  acc_log_plain "$(api_log "$1")" 2>/dev/null | grep -cF -- "$2"
}
append_tenant() { # <API server's file> <name> <token file>
  printf '\n[[tenants]]\nname = "%s"\nauth_epoch = 1\nrevoked = false\ntoken_file = "%s"\narchive_target = "object_storage"\nmax_running_sandboxes = 16\n' \
    "$2" "$3" >> "$1"
  acc_toml_valid "$1" || acc_fail "$1 does not parse with the appended tenant"
}
start_api_bare() { # <replica>: as start_api, but its readiness is the caller's to judge
  local replica="$1" name=api-server f="${config_dir}/api-server.toml" port="${api_port}"
  if [[ "${replica}" == 2 ]]; then name=api-server-2; f="${config_dir}/api-server-2.toml"; port="${api2_port}"; fi
  acc_start "${name}" "$(api_log "${replica}")" env RUST_LOG=agentrun=info,agentrun_cp_api::migration=debug,warn \
    "${bin}/agentrun-api-server" --config "${f}"
  acc_wait_port "${port}" "${name}" 120
}
reload_replica() { # <replica> <reloads before>: SIGHUP, then the replica's log says it reloaded
  local name=api-server
  [[ "$1" == 2 ]] && name=api-server-2
  acc_reload "${name}"
  mc_until 20 eval "(( \$(api_log_count $1 reloaded) > $2 ))"
}
tenant_status() { # <replica> <token file>: what the replica answers the bearer on the list
  mc_http "${work}/tenant-check.json" GET "$(replica_url "$1")/v1/sandboxes?limit=1" "$2"
}
create_on() { # <replica> [token file]: one create through a replica; prints the status, the answer in ${last}
  mc_http "${last}" POST "$(replica_url "$1")/v1/sandboxes" "${2:-${secrets}/tenant-token}" "$(boot_body)"
}
api_metric() { # <replica> <family>: its value in the replica's metrics now
  mc_http "${work}/api-metric.prom" GET "$(replica_url "$1")/internal/v1/metrics" "${secrets}/metrics-scraper-token" > /dev/null
  metric_value "${work}/api-metric.prom" "$2"
}
admin_metric() { # <family> [label filter]: its value in the admin worker's metrics now
  mc_http "${work}/admin.prom" GET "http://127.0.0.1:${admin_metrics_port}/metrics" - > /dev/null
  metric_value "${work}/admin.prom" "$1" "${2-}"
}
admin_reconciles() { # the admin worker's quota reconciles counted since it started
  admin_metric agentrun_admin_quota_reconciles_total
}
reconciled() { local n; n="$(admin_reconciles)"; [[ "${n}" =~ ^[0-9]+$ ]] && (( n > 0 )); }
quota_used() { redis-cli -p "${redis_port}" HGET "${redis_prefix}:quota:${tenant_id}" used 2>/dev/null | tr -d '\r'; }
quota_matches_live() { [[ "$(quota_used)" == "$(running_count)" ]]; }
quota_reconciled_again() { # after the warm drill: the reconcile it held off counts the tenant again
  # No kill, trim or retirement gives a charge back before a reconcile, so the counter the warm
  # drill leaves holds every sandbox it ever made: the creates after it would meet a full quota.
  local before
  before="$(quota_used)"
  stop_admin
  warm_quota_reconcile_secs=30
  start_admin
  if mc_until 120 reconciled; then
    acc_note "the quota reconcile the warm drill held off ran: the tenant's counter went from ${before:-nothing} to $(quota_used)"
  else
    acc_fail "agentrun-admin reconciled no quota within two minutes of its restart (the tenant's counter reads $(quota_used))"
  fi
}
boot_snapshot_names() { # <file> <tenant name>: the boot snapshot holds the tenant
  # A line of its own says what the file is; the snapshot is the rest.
  [[ "$(sed 1d "$1" 2>/dev/null | jpy - "any(t.get('name') == '$2' for t in d['tenants'])")" == true ]]
}
api_ready() { # <replica>
  local port="${api_port}"
  [[ "$1" == 2 ]] && port="${api2_port}"
  [[ "$(curl -s -o /dev/null -w '%{http_code}' --max-time 2 "http://127.0.0.1:${port}/readyz" 2>/dev/null)" == 200 ]]
}
tenant_status_is() { [[ "$(tenant_status "$1" "$2")" == "$3" ]]; } # <replica> <token file> <status>

section_replicas() {
  acc_note "replicas: the second replica's local bucket and boot snapshot"
  local id first_guest="" status reloads_1 reloads_2 old_token extra began k f boot
  local -a ids=()

  stop_api 2
  stop_redis
  # Its readiness is a step of its own: a replica that cannot start without Redis fails it here.
  start_api_bare 2 && mc_until 120 api_ready 2 || acc_fail "the second replica is not ready with Redis stopped"
  status="$(create_on 2)"
  status_is "a replica started with Redis stopped serves a create on its local bucket" 201 "${status}"
  first_guest="$(field sandbox_id)"
  [[ -n "${first_guest}" ]] && ids+=("${first_guest}")
  acc_expect "and says that Redis does not answer" 0 "$(api_metric 2 agentrun_derived_connected)"
  start_redis
  check "the replica connects once Redis answers" \
    mc_until 60 eval "[[ \"\$(api_metric 2 agentrun_derived_connected)\" == 1 ]]"

  # The replica writes its boot snapshot every two seconds; one taken before the store stops is
  # what it boots from.
  mc_until 30 test -s "${mount_dir}/api-boot-2.json" || acc_fail "the second replica wrote no boot snapshot"
  stop_api 2
  stop_store
  # A tenant of its file that the snapshot does not name has to wait for the store.
  acc_secret "${secrets}/tenant-late-token"
  append_tenant "${config_dir}/api-server-2.toml" "${tenant}-late" "${secrets}/tenant-late-token"
  if start_api_bare 2 && mc_until 60 eval "(( \$(api_log_count 2 'the replica boots from its boot snapshot') > 0 ))"; then
    acc_pass "with the store stopped, the replica boots from its boot snapshot"
  else
    acc_fail "the replica logged no boot from its boot snapshot: $(acc_log_plain "$(api_log 2)" | tail -2 | tr '\n' ' ')"
  fi
  if mc_until 60 eval "[[ \"\$(create_on 2)\" == 201 ]]"; then
    id="$(field sandbox_id)"
    ids+=("${id}")
    acc_pass "it serves a create, which reads no store"
    status="$(mc_http "${last}" GET "${api_url}/v1/sandboxes/${id}" "${secrets}/tenant-token")"
    status_is "the other replica reads that sandbox from its node's facts" 200 "${status}"
  else
    acc_fail "the replica booted from its snapshot serves no create: $(head -c 300 "${last}")"
  fi
  status_is "a tenant its snapshot does not name waits for the store" 503 \
    "$(tenant_status 2 "${secrets}/tenant-late-token")"
  start_store
  mc_until 120 api_ready 2 || acc_fail "the second replica is not ready once the store is back"
  check "the replica registers its tenants once the store returns" \
    mc_until 60 eval "(( \$(api_log_count 2 'tenants that waited for the store are registered') > 0 ))"
  check "and serves the one that waited" mc_until 30 tenant_status_is 2 "${secrets}/tenant-late-token" 200

  acc_note "replicas: a tenant bearer rotated on disk"
  old_token="${work}/tenant-token.old"
  cp "${secrets}/tenant-token" "${old_token}"
  acc_secret "${secrets}/tenant-token"
  reloads_1="$(api_log_count 1 reloaded)"
  reloads_2="$(api_log_count 2 reloaded)"
  check "the first replica reloads on SIGHUP" reload_replica 1 "${reloads_1}"
  check "the second replica reloads on SIGHUP" reload_replica 2 "${reloads_2}"
  for k in 1 2; do
    status_is "replica ${k} refuses the old bearer" 401 "$(tenant_status "${k}" "${old_token}")"
    status_is "replica ${k} takes the new bearer" 200 "$(tenant_status "${k}" "${secrets}/tenant-token")"
  done

  acc_note "replicas: a tenant appended to both files"
  extra="${tenant}-extra"
  acc_secret "${secrets}/tenant-extra-token"
  for k in 1 2; do
    status_is "replica ${k} refuses the tenant before it is in its file" 401 "$(tenant_status "${k}" "${secrets}/tenant-extra-token")"
  done
  for f in "${config_dir}/api-server.toml" "${config_dir}/api-server-2.toml"; do
    append_tenant "${f}" "${extra}" "${secrets}/tenant-extra-token"
  done
  reloads_1="$(api_log_count 1 reloaded)"
  reloads_2="$(api_log_count 2 reloaded)"
  check "the first replica reloads with the appended tenant" reload_replica 1 "${reloads_1}"
  check "the second replica reloads with the appended tenant" reload_replica 2 "${reloads_2}"
  for k in 1 2; do
    # The reload registers the tenant with the store; its policy arrives with the next poll.
    mc_until 30 tenant_status_is "${k}" "${secrets}/tenant-extra-token" 200
    status_is "replica ${k} serves the appended tenant" 200 "$(tenant_status "${k}" "${secrets}/tenant-extra-token")"
    status="$(create_on "${k}" "${secrets}/tenant-extra-token")"
    status_is "replica ${k} places the appended tenant's create" 201 "${status}"
    id="$(field sandbox_id)"
    if [[ -n "${id}" ]]; then
      # Another tenant's sandbox is absent, never denied: the cell's tenant reads it as 404.
      status="$(mc_http "${work}/foreign.json" GET "$(replica_url "${k}")/v1/sandboxes/${id}" "${secrets}/tenant-token")"
      status_is "replica ${k} answers another tenant's sandbox 404" 404 "${status}"
      status="$(mc_http "${work}/foreign.json" POST "$(replica_url "${k}")/v1/sandboxes/${id}:pause" \
        "${secrets}/tenant-token" '{"retention":"node_local"}')"
      status_is "replica ${k} answers a pause of another tenant's sandbox 404" 404 "${status}"
      status="$(mc_http "${last}" DELETE "$(replica_url "${k}")/v1/sandboxes/${id}" "${secrets}/tenant-extra-token")"
      status_is "replica ${k} ends the appended tenant's sandbox for its owner" 200 "${status}"
    fi
  done
  for k in 1 2; do
    boot="${mount_dir}/api-boot.json"
    [[ "${k}" == 2 ]] && boot="${mount_dir}/api-boot-2.json"
    if mc_until 20 boot_snapshot_names "${boot}" "${extra}"; then
      acc_pass "replica ${k}'s boot snapshot holds the appended tenant"
    else
      acc_fail "replica ${k}'s boot snapshot does not hold ${extra}"
    fi
  done

  acc_note "replicas: the admin worker restarted with Redis stopped"
  stop_admin
  stop_redis
  start_admin
  sleep 10
  if acc_alive admin; then acc_pass "the admin worker keeps running with Redis stopped"; else acc_fail "the admin worker ended with Redis stopped: $(acc_log_plain "${report_dir}/admin.log" | tail -2 | tr '\n' ' ')"; fi
  acc_expect "agentrun-admin says that Redis does not answer" 0 "$(admin_metric agentrun_derived_connected)"
  check "its quota round fails and says so while Redis is away" \
    mc_until 90 eval '(( $(admin_metric agentrun_admin_quota_rounds_failed_total "reason=\"redis\"") > 0 ))'
  start_redis
  if mc_until 60 reconciled; then
    acc_pass "it reconciles quota once Redis returns (agentrun_admin_quota_reconciles_total $(admin_reconciles))"
  else
    acc_fail "agentrun_admin_quota_reconciles_total is $(admin_reconciles) a minute after Redis returned"
  fi
  acc_expect "agentrun-admin connects once Redis answers" 1 "$(admin_metric agentrun_derived_connected)"

  acc_note "replicas: a reset from scratch"
  stop_admin
  stop_api 1
  stop_api 2
  redis-cli -p "${redis_port}" FLUSHALL > /dev/null || acc_fail "redis-cli FLUSHALL failed"
  began="$(acc_now_ms)"
  start_api 1
  start_api 2
  start_admin
  for k in 1 2; do
    if mc_until 120 eval "[[ \"\$(create_on ${k})\" == 201 ]]"; then
      ids+=("$(field sandbox_id)")
      acc_note "LATENCY replicas reset: a create through replica ${k} $(( $(acc_now_ms) - began )) ms after the reset"
    else
      acc_fail "no create through replica ${k} within two minutes of the reset: $(head -c 300 "${last}")"
    fi
  done
  if [[ -n "${first_guest}" ]]; then
    k="$(owner_index "${first_guest}")"
    if mc_until 120 eval "upgraded '${k:-0}' '${first_guest}' \"\$(mint_connect '${first_guest}')\""; then
      acc_note "LATENCY replicas reset: an agent connection to the first guest $(( $(acc_now_ms) - began )) ms after the reset"
    else
      acc_fail "no agent connection to the first guest within two minutes of the reset"
    fi
  fi
  if mc_until 120 quota_matches_live; then
    acc_note "LATENCY replicas reset: the tenant's quota equals its $(running_count) live sandboxes $(( $(acc_now_ms) - began )) ms after the reset"
  else
    acc_fail "the tenant's quota reads $(quota_used) against $(running_count) live sandboxes two minutes after the reset"
  fi
  for id in "${ids[@]}"; do kill_sandbox "${id}" > /dev/null; done
}

# ---------------------------------------------------------------------------------------------
# After --warm: a second tools release, a node joining warmed, and the toolkit measures.

tools_pool() { echo "$(node_data_dir "$1")/tools"; } # <index>: the node's tools images, <hex>.img
node_up() { [[ -f "$(pid_file_of "$(node_stem "$1")")" ]] && acc_alive "$(node_stem "$1")"; }
metric_or_zero() { local v; v="$(metric_value "$@")"; echo "${v:-0}"; } # as metric_value, 0 when absent

on_drive() { # <id> <image>: 1 when the sandbox's VMM holds an open file equal to the image, else 0
  local pid
  pid="$(vmm_pid "$1")"
  if [[ -n "${pid}" ]]; then holding "$2" "${pid}"; else echo "no VMM"; fi
}

holding() { # <image> [pid]: processes (not agentrund or python) holding an open file equal to the image
  python3 - "$1" "${mount_dir}" "${2:-}" <<'PY'
import hashlib, os, sys
image, mount, only = sys.argv[1], os.path.realpath(sys.argv[2]), sys.argv[3]
size = os.path.getsize(image)


def digest(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


want, known, count = digest(image), {}, 0
for pid in [only] if only else filter(str.isdigit, os.listdir("/proc")):
    try:
        comm = open(f"/proc/{pid}/comm").read().strip()
        fds = os.listdir(f"/proc/{pid}/fd")
    except OSError:
        continue
    if comm.startswith("agentrund") or comm.startswith("python"):
        continue
    for fd in fds:
        try:
            target = os.readlink(f"/proc/{pid}/fd/{fd}")
            if not target.startswith(mount + "/") or not os.path.isfile(target) or os.path.getsize(target) != size:
                continue
            if target not in known:
                known[target] = digest(target)
        except OSError:
            continue
        if known[target] == want:
            count += 1
            break
print(count)
PY
}

drive_holders() { # <hex>: how many live nodes hold the tools image of that digest in their pool
  local k n=0
  for (( k = 0; k < nodes; k++ )); do
    node_up "$k" || continue
    [[ -f "$(tools_pool "$k")/$1.img" ]] && n=$(( n + 1 ))
  done
  echo "${n}"
}

pool_inodes() { # every live node's tools images, "<path> <inode>" a line
  local k
  for (( k = 0; k < nodes; k++ )); do
    node_up "$k" || continue
    find "$(tools_pool "$k")" -maxdepth 1 -name '*.img' -printf '%p %i\n' 2>/dev/null
  done | sort
}

boot_version() { # <template ref>: a boot of it; prints the sandbox ID once it runs
  local id
  id="$(new_sandbox "{\"source\":{\"kind\":\"boot\",\"template\":\"$1\",\"vcpus\":${default_vcpus},\"mem_mib\":${default_mem_mib}}}")" || return 1
  wait_state "${id}" running 120 || { echo "${id} of $1 did not run" >> "${report_dir}/creates.log"; return 1; }
  echo "${id}"
}

section_tools_release() {
  acc_note "a second tools release"
  local base copy second sum ref="${tenant_id}/tools-rel" status k id kept="" v1="" v2="" before after
  # The first drive plus 2 MiB of zeros: the same files under another digest.
  base="$(basename "${tools}")"
  copy="${work}/second-${base}"
  cp --reflink=auto "${tools}" "${copy}" && chmod u+w "${copy}" && truncate -s +2M "${copy}"
  sum="$(sha256sum "${copy}" | cut -d' ' -f1)"
  sed "s/^tools_sha256=.*/tools_sha256=${sum}/" "${tools}.manifest" > "${copy}.manifest"
  register_pushed tools-rel || return
  acc_expect "a version registered before the second release pins the first" cell-tools "$(field tools_release)"
  v1="$(field version)"
  # A sandbox of before the second release: it keeps the agent it was made with, whatever comes.
  if kept="$(boot_version "${ref}@${v1}")"; then
    acc_expect "a sandbox of before the second release runs on the first drive" 1 "$(on_drive "${kept}" "${tools}")"
  else
    acc_fail "a boot of ${ref}@${v1} did not run: $(tail -1 "${report_dir}/creates.log")"
  fi
  acc_stage_tools "${copy}" "${mount_dir}" || { acc_fail "the second tools drive was not staged"; return; }
  second="${ACC_TOOLS}"
  acc_tools_release "${bin}" "${origin_toml}" "${store_url}" "${secrets}/store-admin-token" cell-tools-2
  ACC_TOOLS="${tools}"
  register_pushed tools-rel || return
  acc_expect "the same registration again pins the second release" cell-tools-2 "$(field tools_release)"
  v2="$(field version)"
  acc_expect "it is the next version" "$(( v1 + 1 ))" "${v2}"
  # The push places the second release's drive in every node's tools pool within a pass of
  # agentrun-admin, though no template of the push pinned it when it was staged.
  local hex held
  hex="$(sha256sum "${second}" | cut -d' ' -f1)"
  for (( k = 0; k < nodes; k++ )); do
    node_up "$k" || continue
    held=0
    mc_until 60 test -f "$(tools_pool "$k")/${hex}.img" && held=1
    acc_expect "${node_ids[k]:-$(node_stem "$k")} holds the second release's drive by the push" 1 "${held}"
  done
  acc_expect "no guest runs the second release's drive yet" 0 "$(holding "${second}")"

  if id="$(boot_version "${ref}@${v1}")"; then
    acc_expect "a boot of version ${v1} runs no guest on the second drive" 0 "$(holding "${second}")"
    kill_sandbox "${id}" > /dev/null
  else
    acc_fail "a boot of ${ref}@${v1} did not run: $(tail -1 "${report_dir}/creates.log")"
  fi
  if id="$(boot_version "${ref}@${v2}")"; then
    acc_expect "a boot of version ${v2} runs one guest on the second drive" 1 "$(holding "${second}")"
    kill_sandbox "${id}" > /dev/null
  else
    acc_fail "a boot of ${ref}@${v2} did not run: $(tail -1 "${report_dir}/creates.log")"
  fi

  acc_note "every node restarted with the control plane down"
  before="$(pool_inodes)"
  stop_admin
  stop_api 1
  (( api_replicas )) && stop_api 2
  stop_store
  for (( k = 0; k < nodes; k++ )); do
    node_up "$k" || continue
    stop_control "$k"
    start_control "$k"
  done
  restart_control_plane
  if id="$(boot_version "${ref}@${v2}")"; then
    acc_pass "a boot of version ${v2} runs after the restart"
    kill_sandbox "${id}" > /dev/null
  else
    acc_fail "a boot of version ${v2} did not run after the restart: $(tail -1 "${report_dir}/creates.log")"
  fi
  if [[ -n "${kept}" ]]; then
    acc_expect "the nodes' restart leaves the earlier sandbox its first drive" 1 "$(on_drive "${kept}" "${tools}")"
    status="$(pause "${kept}" '{"retention":"node_local"}')"
    status_is "the earlier sandbox pauses on its node" 200 "${status}"
    if wait_state "${kept}" paused 120 && resume "${kept}" > /dev/null && wait_state "${kept}" running 120; then
      acc_expect "resumed after the second release, it runs on the first drive" 1 "$(on_drive "${kept}" "${tools}")"
      acc_expect "and not on the second" 0 "$(on_drive "${kept}" "${second}")"
    else
      acc_fail "the earlier sandbox did not pause and resume after the second release: $(state_of "${kept}")"
    fi
    kill_sandbox "${kept}" > /dev/null
  fi
  after="$(pool_inodes)"
  # Nothing fetched again: every image the pool held before keeps its inode.
  if [[ -z "$(comm -23 <(echo "${before}") <(echo "${after}"))" ]]; then
    acc_pass "no pool file's inode changed across the restart"
  else
    acc_fail "pool files changed across the restart: $(comm -23 <(echo "${before}") <(echo "${after}") | tr '\n' ' ')"
  fi

  acc_note "the second release retired"
  for (( k = 0; k < nodes; k++ )); do
    find "$(tools_pool "$k")" -maxdepth 1 -name '*.img' -exec touch -d '2 hours ago' {} + 2>/dev/null
  done
  status="$(api DELETE "/v1/templates/${ref}/distribution")"
  status_is "the template's distribution is withdrawn" 200 "${status}"
  status="$(store_call "${secrets}/store-admin-token" POST /internal/v1/tools-releases/cell-tools-2:retire)"
  status_is "the second release is retired" 200 "${status}"
  local evicted=0
  mc_until 60 eval "(( \$(drive_holders ${hex}) == 0 ))" && evicted=1
  acc_expect "every node evicted the retired release's drive once the push dropped it" 1 "${evicted}"
  if id="$(boot_version "${ref}@${v2}")"; then
    acc_expect "a boot of version ${v2}, which still pins it, fetches it again and runs it" 1 "$(holding "${second}")"
    acc_expect "and a node holds it again" 1 "$(( $(drive_holders "${hex}") > 0 ))"
    status="$(kill_sandbox "${id}")"
    status_is "the boot of the retired release is killed" 200 "${status}"
  else
    acc_fail "a version pinning the retired release did not boot: $(tail -1 "${report_dir}/creates.log")"
  fi

  if [[ -z "${ACC_NODE_MINOR_BIN:-}" ]]; then
    acc_skip "nodes on a newer agent-wire minor: ACC_NODE_MINOR_BIN names no build"
    return
  fi
  acc_note "every node restarted on a build of a newer agent-wire minor"
  local paused=""
  if paused="$(boot_version "${ref}@${v1}")"; then
    pause "${paused}" '{"retention":"node_local"}' > /dev/null
    wait_state "${paused}" paused 60 || acc_fail "the first release's guest did not pause"
  fi
  local before_wires="" after_wires=""
  for (( k = 0; k < nodes; k++ )); do
    node_up "$k" || continue
    before_wires+="$(node_lines "$k" "the guest agent wires the node speaks" | tail -1 | line_field agent_wires) "
    stop_control "$k"
    start_control "$k" "${ACC_NODE_MINOR_BIN}"
    after_wires+="$(node_lines "$k" "the guest agent wires the node speaks" | tail -1 | line_field agent_wires) "
  done
  # Each node's highest wire: the same major as before, at a newer minor.
  if python3 -I - "${before_wires}" "${after_wires}" <<'PY'
import sys


def highest(text):
    return [max(tuple(map(int, wire.split("."))) for wire in node.split(",")) for node in text.split()]


before, after = highest(sys.argv[1]), highest(sys.argv[2])
sys.exit(not (before and len(before) == len(after) and all(b[0] == a[0] and b[1] < a[1] for b, a in zip(before, after))))
PY
  then
    acc_pass "every node runs a build of the same agent wire major at a newer minor (${before_wires}to ${after_wires})"
  else
    acc_fail "the nodes speak ${after_wires:-no wire they name}, not the major of ${before_wires:-none} at a newer minor"
  fi
  if [[ -n "${paused}" ]]; then
    resume "${paused}" > /dev/null
    if wait_state "${paused}" running 120 && [[ "$(guest "${paused}" 'echo answered' | tr -d '\r')" == answered ]]; then
      acc_pass "a newer minor resumes a paused guest of the first release"
    else
      acc_fail "a newer minor did not resume the first release's paused guest ($(state_of "${paused}"))"
    fi
    kill_sandbox "${paused}" > /dev/null
  fi
  if id="$(boot_version "${ref}")" && [[ "$(guest "${id}" 'echo answered' | tr -d '\r')" == answered ]]; then
    acc_pass "a newer minor boots a guest that answers"
  else
    acc_fail "a newer minor booted no guest that answers"
  fi
  [[ -n "${id}" ]] && kill_sandbox "${id}" > /dev/null
  for (( k = 0; k < nodes; k++ )); do
    node_up "$k" || continue
    stop_control "$k"
    start_control "$k"
  done
}

join_held() { # <index> <count>: the node holds that many templates at their first push
  local file="${work}/join.prom"
  node_metrics "$1" "${file}" > /dev/null
  [[ "$(metric_value "${file}" agentrun_template_targets 'state="held"')" == "$2" ]]
}

join_fills() { # <index>: the startup checkpoints the node holds or made ready
  node_metrics "$1" "${work}/join.prom" > /dev/null
  echo $(( $(metric_or_zero "${work}/join.prom" agentrun_startup_fill_checkpoints 'state="held"') \
    + $(metric_or_zero "${work}/join.prom" agentrun_startup_fill_checkpoints 'state="ready"') ))
}
join_filled() { (( $(join_fills "$1") >= $2 )); } # <index> <count>

section_join_warmed() {
  local j=$(( nodes - 1 )) stem toml status toolkit ntemplates ntoolkits report began file held
  local distributed="${work}/distributed.json" pushed="${work}/pushed.json" kit_image="" kept_before=""
  stem="$(node_stem "${j}")"
  toml="$(node_toml "${j}")"
  acc_note "${stem} joins after the warm drill"
  # The warm drill's snapshot template goes to full, and a toolkit is pushed.
  status="$(api PUT "/v1/templates/${tenant_id}/warm-snap/distribution" '{"level":"full"}')"
  status_is "the warm drill's snapshot template goes to full" 200 "${status}"
  api GET /v1/toolkits > /dev/null
  toolkit="$(jpy "${last}" '[t["toolkit_id"] for t in d.get("toolkits", []) if t.get("state") == "ready"][0]')"
  if [[ -z "${toolkit}" ]]; then
    toolkit="$(publish_toolkit "$(toolkit_url kit-1.tar)")"
  fi
  if [[ -n "${toolkit}" ]]; then
    status="$(api PUT "/v1/toolkits/${toolkit}/distribution" '{"pushed":true}')"
    status_is "the toolkit is pushed" 200 "${status}"
  else
    acc_fail "no ready toolkit to push"
  fi
  status="$(store_call "${secrets}/store-admin-token" GET /internal/v1/templates/distributed)"
  status_is "the store lists the distributed templates" 200 "${status}"
  cp "${last}" "${distributed}"
  status="$(store_call "${secrets}/store-admin-token" GET /internal/v1/toolkits/pushed)"
  status_is "the store lists the pushed toolkits" 200 "${status}"
  cp "${last}" "${pushed}"
  ntemplates="$(jpy "${distributed}" 'len(d["templates"])')"
  ntoolkits="$(jpy "${pushed}" 'len(d["toolkits"])')"
  start_remote "${j}"
  start_net "${j}"

  if (( join_cold )); then
    began="$(acc_now_ms)"
    start_control "${j}"
    live_nodes="${nodes}"
    if mc_until 600 join_held "${j}" "${ntemplates}"; then
      acc_note "MEASURE join-cold: ${stem} held its ${ntemplates} template(s) $(( $(acc_now_ms) - began )) ms after it started with no warm-up"
    else
      acc_fail "join-cold: ${stem} did not hold its ${ntemplates} template(s) within ten minutes"
    fi
    return
  fi

  report="${work}/warm-up.json"
  local -a envs
  mapfile -t envs < <(node_env "${j}")
  acc_unit_bounds "${ACC_TREE}/deploy/systemd/agentrund.service"
  began="$(acc_now_ms)"
  (
    ulimit -n 1048576
    exec ${ACC_BOUNDS[@]+"${ACC_BOUNDS[@]}"} env RUST_LOG="${ACC_NODE_RUST_LOG:-agentrun=info,warn}" "${envs[@]}" \
      "${bin}/agentrund" --config "${toml}" --warm-up-templates "${distributed}" --warm-up-toolkits "${pushed}"
  ) > "${report}" 2>> "${report_dir}/${stem}-warm-up.log"
  status=$?
  # The work directory goes with the run: the warm-up's report, which names why an item is
  # not held, and the two sets it was given are kept with the logs.
  cp "${report}" "${report_dir}/${stem}-warm-up.json" 2>/dev/null || true
  cp "${distributed}" "${report_dir}/${stem}-warm-up-templates.json" 2>/dev/null || true
  cp "${pushed}" "${report_dir}/${stem}-warm-up-toolkits.json" 2>/dev/null || true
  acc_note "MEASURE join-warmed: the warm-up took $(( $(acc_now_ms) - began )) ms"
  acc_expect "the warm-up exits 0" 0 "${status}"
  acc_expect "its report is complete" true "$(jv "${report}" complete)"
  acc_expect "it holds every distributed template" "${ntemplates}" \
    "$(jpy "${report}" 'len([i for i in d["items"] if i["kind"] == "template" and i["state"] == "held"])')"
  acc_expect "it holds every pushed toolkit" "${ntoolkits}" \
    "$(jpy "${report}" 'len([i for i in d["items"] if i["kind"] == "toolkit" and i["state"] == "held"])')"
  # A startup snapshot is laid out and filled by the control process once it runs: the report names it.
  acc_expect "it names each startup snapshot the node lays out once it runs" \
    "$(jpy "${distributed}" '" ".join(sorted(s["artifact_id"] for t in d["templates"] if t["level"] != "head" for s in t["startups"]))')" \
    "$(jpy "${report}" '" ".join(sorted(s for i in d["items"] for s in i.get("startups_to_fill", [])))')"
  acc_expect "it holds the tools image and the kernel each template pins" \
    "$(jpy "${distributed}" '" ".join(sorted({t[f]["digest"] for t in d["templates"] if t["level"] != "head" for f in ("tools", "kernel") if t.get(f)}))')" \
    "$(jpy "${report}" '" ".join(sorted({x for i in d["items"] for x in i.get("tools", [])}))')"
  local hex
  hex="$(jpy "${pushed}" 'd["toolkits"][0]["digest"].split(":")[-1]' 2>/dev/null)"
  [[ -n "${hex}" ]] && kit_image="$(find "${mount_dir}/${stem}" -path '*/toolkits/*' -name "*${hex}*" -type f 2>/dev/null | head -1)"
  [[ -n "${kit_image}" ]] && kept_before="$(stat -c '%i %Y' "${kit_image}")"
  # The remote process served the warm-up: what it fetched by then is the set's.
  mc_http "${work}/joined-remote.prom" GET "$(acc_metrics_url "${toml}" remote)/metrics" - > /dev/null
  local set_fetched
  set_fetched=$(( $(metric_or_zero "${work}/joined-remote.prom" agentrun_remote_fetched_bytes_total 'kind="fill"') \
    - $(metric_or_zero "${work}/joined-remote.prom" agentrun_remote_fill_bytes_total) ))
  start_control "${j}"
  live_nodes="${nodes}"
  if mc_until 120 join_held "${j}" "${ntemplates}"; then
    acc_pass "started for real, ${stem} holds every template at its first push (${ntemplates})"
  else
    acc_fail "${stem} holds $(metric_value "${work}/join.prom" agentrun_template_targets 'state="held"') of ${ntemplates} templates"
  fi
  file="${work}/join.prom"
  held="$(jpy "${distributed}" 'len([s for t in d["templates"] if t["level"] == "full" for s in t["startups"]])')"
  held="${held:-0}"
  if mc_until 120 join_filled "${j}" "${held}"; then
    acc_pass "it lays out the startup snapshots (${held} of the templates at full held or ready)"
  else
    acc_fail "it laid out $(join_fills "${j}") of ${held} startup snapshots"
  fi
  # Two hydration passes.
  sleep 12
  node_metrics "${j}" "${file}" > /dev/null
  acc_expect "it misses no byte after two hydration passes" 0 "$(metric_value "${file}" agentrun_hydration_missing_bytes)"
  if [[ -n "${kit_image}" ]]; then
    acc_expect "it kept the toolkit image it warmed up (inode and mtime)" "${kept_before}" "$(stat -c '%i %Y' "${kit_image}" 2>/dev/null)"
  else
    acc_fail "the warm-up laid out no toolkit image under ${mount_dir}/${stem}"
  fi
  # What its remote process fetched was the startup snapshots' data and documents, no file of the set.
  mc_http "${work}/joined-remote.prom" GET "$(acc_metrics_url "${toml}" remote)/metrics" - > /dev/null
  local refetched
  refetched=$(( $(metric_or_zero "${work}/joined-remote.prom" agentrun_remote_fetched_bytes_total 'kind="fill"') \
    - $(metric_or_zero "${work}/joined-remote.prom" agentrun_remote_fill_bytes_total) - set_fetched ))
  if (( refetched < 1048576 )); then
    acc_pass "its remote process fetched none of the set's files again (${refetched} bytes, its documents)"
  else
    acc_fail "its remote process fetched ${refetched} bytes beside the startup snapshots' fills"
  fi
  # A restart of the joined node.
  local pulls_before
  pulls_before="$(node_lines "${j}" "a pushed template's pull ended" | wc -l)"
  stop_control "${j}"
  start_control "${j}"
  if mc_until 120 join_held "${j}" "${ntemplates}"; then
    acc_pass "the node keeps every template it pulled across the restart (${ntemplates})"
  else
    acc_fail "after its restart ${stem} holds $(metric_value "${work}/join.prom" agentrun_template_targets 'state="held"') of ${ntemplates} templates"
  fi
  acc_expect "and pulls none again" "${pulls_before}" "$(node_lines "${j}" "a pushed template's pull ended" | wc -l)"
}

# ---------------------------------------------------------------------------------------------
# The modes another drill runs over this cell.

sub_drill() { # <flag> <script> [args...]: a mode another drill runs, over this cell
  local flag="$1" script="$2"
  shift 2
  if [[ -x "${script}" ]]; then
    run_subdrill "${flag#--}" "${report_dir}/${flag#--}.log" "${script}" "$@"
  else
    acc_fail "the ${flag} drill: ${script} is missing or not executable"
  fi
}

# The environment a mode's drill reads the cell from, by the names each sub-drill asserts.
export_cell() {
  local k stems=() endpoints=() names=() uids=() ingresses=() data_dirs=() pid_files=() metrics=()
  local system_dirs=() configs=()
  local control_tokens=() remote_pids=()
  # A node that joins after the warm drill is not the warm drill's to see.
  for (( k = 0; k < live_nodes; k++ )); do
    local stem
    stem="$(node_stem "$k")"
    stems+=("${stem}")
    endpoints+=("$(node_url "$k")")
    names+=("${node_ids[k]}")
    uids+=("${node_uids[k]:-}")
    ingresses+=("$(node_ingress_url "$k")")
    data_dirs+=("$(node_data_dir "$k")")
    system_dirs+=("$(node_system_dir "$k")")
    pid_files+=("$(pid_file_of "${stem}"),$(pid_file_of "${stem}-remote"),$(pid_file_of "${stem}-net")")
    metrics+=("$(node_url "$k")/metrics")
    control_tokens+=("${secrets}/${stem}-control-token")
    remote_pids+=("$(pid_of "${stem}-remote")")
    configs+=("$(node_toml "$k")")
  done
  # The template image every sub-drill registers for itself.
  if (( warm || fault || burst || e2b )) && [[ -z "${ACC_OVERLAY_OBJECTS:-}" ]]; then
    acc_overlay_root "${mount_dir}/rootfs.ext4" "${mount_dir}/overlay-cell" "${bin}" \
      || acc_fail "the cell's template image was not encoded for its sub-drill"
  fi
  # A sub-drill that cannot register its template cannot run.
  if (( warm || fault || burst || e2b )); then
    [[ -n "${ACC_OVERLAY_OBJECTS:-}" ]] && acc_overlay_digest "${ACC_OVERLAY_OBJECTS}" > /dev/null \
      || acc_die "the cell has no encoded template image for its sub-drill to register"
  fi
  # The burst's second template has content of its own: over the same image the nodes hold every byte
  # already, and a create of it pulls nothing.
  if (( burst )); then
    cp --reflink=auto "${mount_dir}/rootfs.ext4" "${mount_dir}/rootfs-origin.ext4" \
      && head -c 67108864 /dev/urandom > "${work}/burst-origin.bin" \
      && debugfs -w -R "write ${work}/burst-origin.bin /burst-origin.bin" "${mount_dir}/rootfs-origin.ext4" 2>> "${work}/debugfs.log" \
      && debugfs -R "stat /burst-origin.bin" "${mount_dir}/rootfs-origin.ext4" 2>&1 | grep -q '^Inode:' \
      || acc_die "the burst's second template image was not made: $(tail -1 "${work}/debugfs.log")"
    rm -f "${work}/burst-origin.bin"
    CELL_ORIGIN_TEMPLATE_OBJECTS="$(
      acc_overlay_root "${mount_dir}/rootfs-origin.ext4" "${mount_dir}/overlay-burst-origin" "${bin}" > /dev/null \
        && printf '%s\n' "${ACC_OVERLAY_OBJECTS}"
    )" || acc_die "the burst's second template image was not encoded"
    export CELL_ORIGIN_TEMPLATE_OBJECTS
  fi
  export CELL_API_ENDPOINT="${api_url}" CELL_TENANT_TOKEN_FILE="${secrets}/tenant-token"
  # A sub-drill speaks to an API that answers over TLS through the cell's authority.
  if [[ "${api_url}" == https://* ]]; then
    export CELL_CA_FILE="${certs}/ca.crt"
    [[ -f "${certs}/drill.crt" ]] \
      && export CELL_CLIENT_CERT_FILE="${certs}/drill.crt" CELL_CLIENT_KEY_FILE="${certs}/drill.key"
  fi
  export CELL_TENANT="${tenant}" CELL_TENANT_ID="${tenant_id}"
  export CELL_BENCH_BIN="${bin}/agentrun-bench" CELL_BENCH_VCPUS="${default_vcpus}" CELL_BENCH_MEM_MIB="${default_mem_mib}"
  export CELL_TEMPLATE=acceptance CELL_REMOTE_IMAGE_BIN="${bin}/agentrun-remote-image"
  export CELL_ORIGIN_CONFIG="${origin_toml}" CELL_TEMPLATE_OBJECTS="${ACC_OVERLAY_OBJECTS:-}"
  export CELL_ACCEPTANCE_DIR="${PWD}/scripts" ACC_TEMPLATE_BACKEND="${template_backend}"
  export CELL_NODE_CONTROL_TOKEN_FILE="${control_tokens[0]}" CELL_NODE_CONTROL_TOKEN_FILES="${control_tokens[*]}"
  export CELL_NODE_ENDPOINT="${endpoints[0]}" CELL_NODE_ENDPOINTS="${endpoints[*]}"
  export CELL_NODE_NAMES="${names[*]}" CELL_NODE_UIDS="${uids[*]}" CELL_NODE_STEMS="${stems[*]}"
  export CELL_NODE_INGRESSES="${ingresses[*]}" CELL_NODE_DATA_DIRS="${data_dirs[*]}"
  export CELL_NODE_SYSTEM_DIRS="${system_dirs[*]}"
  export CELL_NODE_PID_FILES="${pid_files[*]}" CELL_NODE_METRICS="${metrics[*]}"
  export CELL_REMOTE_PIDS="${remote_pids[*]}" CELL_REPLICA_PERIOD_SECS="${CELL_REPLICA_PERIOD_SECS:-30}"
  export CELL_STORE_URL="${store_url}" CELL_STORE_ADMIN_TOKEN_FILE="${secrets}/store-admin-token"
  export CELL_STORE_TOKEN_FILE="${secrets}/store-token" CELL_METRICS_TOKEN_FILE="${secrets}/metrics-scraper-token"
  export CELL_PROXY_URL="${proxy_url}" CELL_PROXY_PORT="${proxy_port}" CELL_ADMIN_METRICS="127.0.0.1:${admin_metrics_port}"
  export CELL_REDIS_PORT="${redis_port}" CELL_REDIS_KEY_PREFIX=acc
  export CELL_AGENTRUND_BIN="${bin}/agentrund" CELL_AGENTRUN_BIN="${bin}/agentrun"
  export CELL_REPORT_DIR="${report_dir}" CELL_WORK="${work}"
  # The warm drill: the nodes' files, the policy inputs, and a shape no node can host.
  export CELL_NODE_CONFIG="${configs[0]}" CELL_NODE_CONFIGS="${configs[*]}"
  export CELL_UNHOSTABLE_MEM_MIB=$(( 32 * memtotal_mib )) CELL_API_CONFIG="${config_dir}/api-server.toml"
  export CELL_POLICY_DIR="${config_dir}/egress-policies" CELL_DENY_ALWAYS="${config_dir}/deny.always"
  export CELL_POLICY_POLL_SECS=5
  export AGENTRUN_FIRECRACKER="${firecracker}" AGENTRUN_KERNEL="${kernel}"
  if (( witness_made )); then
    export CELL_DNS_WITNESS_V4="${witness_v4}" CELL_DNS_WITNESS_V6="${witness_v6}"
    export CELL_DNS_WITNESS_PORT="${witness_port}" CELL_DNS_WITNESS_ANSWER="${witness_answer}"
    export CELL_DNS_WITNESS_LOG="${witness_log}" CELL_DNS_WITNESS_ALLOWED_PORT="${witness_allowed_port}"
    export CELL_DNS_WITNESS_DENIED_PORT="${witness_denied_port}"
  fi
  (( toolkits )) && export CELL_TOOLKIT_SOURCE="$(toolkit_url kit-1.tar)"
  if (( live_mounts )); then
    export CELL_LIVEMOUNT_STORE="http://127.0.0.1:${s3_port}"
    # An e2b volume mount names the provider's volume, and its credential by the file the nodes
    # read it from.
    export CELL_E2B_VOLUME="s3://livemount" CELL_E2B_VOLUME_QUERY="secret=livemount"
  fi
  # The e2b drill.
  export CELL_E2B_KEY_FILE="${secrets}/e2b-key" CELL_E2B_PATH_PREFIX="${e2b_prefix}" CELL_E2B_DOMAIN="${e2b_domain}"
  # The pinned SDK's interpreter: the one named, else the environment the verification script
  # builds, where it builds it.
  local e2b_python="${AGENTRUN_E2B_PYTHON:-}"
  if [[ -z "${e2b_python}" ]]; then
    local sdk_cache="${AGENTRUN_E2B_SDK_CACHE:-${XDG_CACHE_HOME:-${HOME}/.cache}/agentrun/e2b-sdk}"
    local sdk_release
    sdk_release="$(sed -n 's/^e2b==\([^ ]*\).*/\1/p' crates/control-plane/e2b/conformance/requirements.txt)"
    [[ -x "${sdk_cache}/${sdk_release}/venv/bin/python" ]] && e2b_python="${sdk_cache}/${sdk_release}/venv/bin/python"
  fi
  export CELL_E2B_PYTHON="${e2b_python}" CELL_GUEST_PROFILE="${guest_profile}"
  export CELL_E2B_REACH_NAME="${CELL_E2B_REACH_NAME:-example.com}"
}

envd_sampled() { # <id>: the sandbox's usage carries the SDK daemon's figures
  [[ "$(api GET "/v1/sandboxes/$1/usage")" == 200 && -n "$(jv "${last}" envd.cpu_count)" ]]
}

e2b_inline_archived_resume() { # after the e2b drill, which registered its template e2b
  acc_note "an e2b sandbox with an inline policy, archived and resumed"
  policy_reads_mark
  local id status file="${work}/e2b-inline.json" metrics="${work}/e2b-metrics.json"
  status="$(mc_http "${file}" POST "${api_url}${e2b_prefix}/sandboxes" - \
    '{"templateID":"e2b","timeout":300,"network":{"denyOut":["192.0.2.0/24"]}}' \
    -H "X-API-KEY: $(cat "${secrets}/e2b-key")")"
  status_is "an e2b create that narrows its egress answers" 201 "${status}"
  [[ "${status}" == 201 ]] || { acc_note "$(head -c 300 "${file}")"; return; }
  id="$(jv "${file}" sandboxID)"
  mc_until 60 envd_sampled "${id}" || acc_fail "its usage carries no figures of the SDK daemon: $(head -c 300 "${last}")"
  status="$(mc_http "${metrics}" GET "${api_url}${e2b_prefix}/sandboxes/${id}/metrics" - "" \
    -H "X-API-KEY: $(cat "${secrets}/e2b-key")")"
  status_is "its e2b metrics answer" 200 "${status}"
  if [[ "$(jpy "${metrics}" 'len(d) == 1 and d[0]["cpuCount"] >= 1 and d[0]["memTotal"] > 0' 2>/dev/null)" == true ]]; then
    acc_pass "as one sample of the SDK daemon's figures"
  else
    acc_fail "the e2b metrics are not one sample of the daemon's figures: $(head -c 300 "${metrics}")"
  fi
  status="$(pause "${id}" '{"retention":"archived"}')"
  status_is "it pauses into an archive" 202 "${status}"
  mc_until 120 anchor_state_is "${id}" archived
  acc_expect "and is archived" archived "$(jv "${last}" state)"
  status="$(resume "${id}")"
  status_is "its resume from the archive answers" 200 "${status}"
  if wait_state "${id}" running 120; then
    acc_pass "and the sandbox runs again"
  else
    acc_fail "the archived e2b sandbox did not resume: $(head -c 300 "${last}")"
  fi
  policy_reads_none
  status="$(kill_sandbox "${id}")"
  status_is "the e2b sandbox with an inline policy is ended" 200 "${status}"
}

# ---------------------------------------------------------------------------------------------
# --disk-versions: a data disk that keeps versions, in a cell.

versions_call() { # <method> <sandbox id> [path after /disk-versions] [body]: prints the status
  api "$1" "/v1/sandboxes/$2/disk-versions${3-}" "${4-}"
}
take_version() { # <sandbox id> <key> [body]: prints the status; the version in ${last}
  MC_KEY="$2" versions_call POST "$1" "" "${3:-${empty_body}}"
}
listed_versions() { # <sandbox id>: the sequences the list answers, oldest first, in one line
  versions_call GET "$1" "?limit=1000" > /dev/null
  jpy "${last}" '" ".join(str(v["sequence"]) for v in d["versions"]) if d else "unanswered"'
}
versions_are() { [[ "$(listed_versions "$1")" == "$2" ]]; } # <sandbox id> <sequences>
version_body_root() { # <version id>: a boot whose root begins as the root of that version
  boot_body "" "" ",\"disk_versions\":{\"root_from_version\":\"$1\"}"
}
version_body() { # <version id>: a boot whose data disk begins as it
  boot_body "" "" ",\"data_disk\":{\"path\":\"/work\",\"size_gib\":1,\"from_version\":\"$1\"}"
}
work_files() { # <sandbox id>: what the guest reads on its data disk, in one line
  guest "$1" 'cd /work && for f in a b c; do [ -f "$f" ] && printf "%s=%s " "$f" "$(cat "$f")"; done' | tr -d '\r'
}
root_body() { # [version id]: a boot that keeps versions of its root, over that version
  local from=
  [ -n "${1-}" ] && from=",\"root_from_version\":\"$1\""
  boot_body "" "" ",\"disk_versions\":{\"root\":true${from}}"
}
root_files() { # <sandbox id>: what the guest reads in the root's own directory, in one line
  guest "$1" 'cd /var/tmp && for f in a b c; do [ -f "$f" ] && printf "%s=%s " "$f" "$(cat "$f")"; done' \
    | tr -d '\r'
}
root_is_volatile() { # <sandbox id>: whether the guest's root overlay is mounted volatile
  guest "$1" 'grep -c " / overlay .*volatile" /proc/self/mounts || true' | tr -d '\r'
}

both_body() { # [version id]: a boot whose data disk and root keep versions, both from that one
  # The space of the versions is as large as both disks where nothing names it, and the volume of
  # this drill has no room for two such sandboxes.
  local from= root= rules='"rules":{"max_bytes":1073741824}'
  [ -n "${1-}" ] && from=",\"from_version\":\"$1\"" root=",\"root_from_version\":\"$1\""
  boot_body "" "" ",\"data_disk\":{\"path\":\"/work\",\"size_gib\":1${from}},\"disk_versions\":{\"root\":true${root},${rules}}"
}

# A sandbox whose two disks keep versions: one take holds both as they were at one instant, and
# a clone begins with both.
section_both_versions() {
  local id child version status
  if ! id="$(new_sandbox "$(both_body)")"; then
    acc_fail "the sandbox whose two disks keep versions was not served: $(head -c 300 "${last}")"
    return
  fi
  guest_writes "${id}" /var/tmp/a root-one > /dev/null
  guest_writes "${id}" /work/a work-one > /dev/null
  status="$(take_version "${id}" bv-take-1 '{"root":true}')"
  status_is "a take of both disks answers 201" 201 "${status}" || { kill_sandbox "${id}"; return; }
  version="$(field id)"
  acc_expect "the version names the size of each disk" "true true" \
    "$(jpy "${last}" '"{} {}".format(d.get("root_disk_bytes", 0) > 0, d.get("data_disk_bytes", 0) > 0).lower()')"
  acc_expect "the guest runs on after the cut of both" "b" "$(guest_writes "${id}" /work/b b | tr -d '\r')"
  guest_writes "${id}" /var/tmp/b b > /dev/null
  if child="$(new_sandbox "$(both_body "${version}")")"; then
    acc_expect "the clone has both disks of the version" "a=root-one a=work-one " \
      "$(root_files "${child}")$(work_files "${child}")"
    status="$(take_version "${child}" bv-take-child '{"root":true}')"
    status_is "and takes both of its own" 201 "${status}"
    kill_sandbox "${child}" > /dev/null
  else
    acc_fail "the clone of both disks was not served: $(head -c 300 "${last}")"
  fi
  status="$(kill_sandbox "${id}")"
  status_is "the sandbox whose two disks keep versions is ended" 200 "${status}"
}

# A sandbox whose root keeps versions: the overlay keeps its syncs, a version holds what the
# guest installed in its root, and a clone of that version boots with those files.
section_root_versions() {
  local id child v1 status
  if ! id="$(new_sandbox "$(root_body)")"; then
    acc_fail "the sandbox whose root keeps versions was not served: $(head -c 300 "${last}")"
    return
  fi
  acc_expect "its root overlay keeps its syncs" 0 "$(root_is_volatile "${id}")"
  acc_expect "the guest writes its root" "one" \
    "$(guest_writes "${id}" /var/tmp/a one | tr -d '\r')"
  status="$(take_version "${id}" rv-take-1 '{"root":true}')"
  status_is "a take of the root answers 201" 201 "${status}" || { kill_sandbox "${id}"; return; }
  v1="$(field id)"
  acc_expect "the version names the size of the root and no data disk" "true false" \
    "$(jpy "${last}" '"{} {}".format(d.get("root_disk_bytes", 0) > 0, "data_disk_bytes" in d).lower()')"
  guest_writes "${id}" /var/tmp/b two > /dev/null
  # A clone of the version: the files of the version are there, the later write is not, and
  # the clone's own root is volatile again, since its create asked for no versions.
  if child="$(new_sandbox "$(version_body_root "${v1}")")"; then
    acc_expect "the clone's root has the files of the version" "a=one " "$(root_files "${child}")"
    acc_expect "and the clone's root is volatile" 1 "$(root_is_volatile "${child}")"
    status="$(take_version "${child}" rv-take-child '{"root":true}')"
    status_is "a take of the root on a clone that asked for none answers 409" 409 "${status}"
    kill_sandbox "${child}" > /dev/null
  else
    acc_fail "the clone of a root version was not served: $(head -c 300 "${last}")"
  fi
  acc_expect "the source's root is as the guest left it" "a=one b=two " "$(root_files "${id}")"
  status="$(take_version "${id}" rv-take-2 '{"root":true,"durable":true}')"
  status_is "a durable version of the root answers 400" 400 "${status}"
  acc_expect "the message says that a root is never durable" true \
    "$(jpy "${last}" '"never durable" in d.get("message", "")')"
  status="$(kill_sandbox "${id}")"
  status_is "the sandbox whose root keeps versions is ended" 200 "${status}"
}

version_field() { # <sandbox id> <version id> <field>: what the list says of the version
  versions_call GET "$1" "?limit=1000" > /dev/null
  jpy "${last}" "' '.join(str(v.get('$3', '')) for v in d.get('versions', []) if v['id'] == '$2')"
}
version_is() { # <sandbox id> <version id> <field> <value>
  [[ "$(version_field "$1" "$2" "$3")" == "$4" ]]
}
amend_version() { # <sandbox id> <version id> <key> <body>: prints the status
  MC_KEY="$3" versions_call PATCH "$1" "/$2" "$4"
}
imports_fetched() { # <node index>: how many disk versions the node has read from the origin
  node_metrics "$1" "${work}/dv-imports.prom" > /dev/null
  metric_value "${work}/dv-imports.prom" agentrun_disk_version_imports_ended_total 'end="fetched"'
}

# Durable versions: they are uploaded behind the take, start on a node that has nothing of them,
# and outlive their sandbox.
section_durable_versions() {
  local id child status k other v1 v2 v3 v4 before i
  local disk=',"data_disk":{"path":"/work","size_gib":1},"disk_versions":{"rules":{"keep_last_count":10}}'
  if ! id="$(new_sandbox "$(boot_body "" "" "${disk}")")"; then
    acc_fail "the sandbox of the durable versions was not served: $(head -c 300 "${last}")"
    return
  fi
  k="$(owner_index "${id}")"
  other="$(next_node "${k}")"
  guest_writes "${id}" /work/a one > /dev/null
  status="$(take_version "${id}" du-take-1 '{"durable":true}')"
  status_is "a take of a durable version answers 201" 201 "${status}" || { kill_sandbox "${id}"; return; }
  v1="$(field id)"
  acc_expect "its answer waits for no upload" uploading "$(field durability)"
  check "the version is durable within 60 s" mc_until 60 version_is "${id}" "${v1}" durability durable
  guest_writes "${id}" /work/b two > /dev/null
  take_version "${id}" du-take-2 > /dev/null
  v2="$(field id)"
  acc_expect "a take that does not ask stays on its node" local "$(field durability)"
  status="$(amend_version "${id}" "${v2}" du-amend-2 '{"durable":true}')"
  status_is "asking for it later answers 200" 200 "${status}"
  check "and it is durable within 60 s" mc_until 60 version_is "${id}" "${v2}" durability durable
  guest_writes "${id}" /work/c three > /dev/null
  take_version "${id}" du-take-3 '{"durable":true}' > /dev/null
  v3="$(field id)"
  check "a third one is durable within 60 s" mc_until 60 version_is "${id}" "${v3}" durability durable
  take_version "${id}" du-take-4 '{"durable":true}' > /dev/null
  v4="$(field id)"
  check "one above the tenant's three stays local and says why" \
    mc_until 60 version_is "${id}" "${v4}" upload_refused over_quota
  acc_expect "it is no less a version of its node" local "$(version_field "${id}" "${v4}" durability)"

  # The node that took them takes no creates: a durable version starts on the other one.
  status="$(node_admin "${k}" POST /v1/drain '{}')"
  status_is "the versions' node is drained" 200 "${status}"
  before="$(imports_fetched "${other}")"
  for i in 1 2; do
    # The API server hears of the drain with the node's next frame.
    status="$(create_retried "$(boot_body "" "" ",\"timeout_secs\":10,\"data_disk\":{\"path\":\"/work\",\"size_gib\":1,\"from_version\":\"${v1}\"}")" 40)"
    if ! status_is "create ${i} from a version of the drained node is served" 201 "${status}"; then
      continue
    fi
    child="$(field sandbox_id)"
    acc_expect "it runs on the other node" "${other}" "$(owner_index "${child}")"
    acc_expect "and its disk is the version's" "a=one " "$(work_files "${child}")"
    acc_expect "the guest writes it" "b" "$(guest_writes "${child}" /work/b b | tr -d '\r')"
    status="$(take_version "${child}" "du-take-child-${i}")"
    status_is "a take of the clone answers 201" 201 "${status}"
    kill_sandbox "${child}" > /dev/null
  done
  acc_expect "the two of them read the origin once" 1 "$(( $(imports_fetched "${other}") - ${before:-0} ))"
  status="$(create "$(boot_body "" "" ",\"timeout_secs\":5,\"data_disk\":{\"path\":\"/work\",\"size_gib\":1,\"from_version\":\"${v4}\"}")")"
  status_is "a create from a version that only the drained node has answers 503" 503 "${status}"
  acc_expect "and may be sent again" true "$(field retryable)"
  status="$(node_admin "${k}" DELETE /v1/drain)"
  status_is "the node is undrained" 200 "${status}"
  acc_expect "the source ran on all the while" "a=one b=two c=three " "$(work_files "${id}")"

  # The source ends, and the durable versions stay.
  status="$(kill_sandbox "${id}")"
  status_is "the source of the durable versions is ended" 200 "${status}"
  if child="$(new_sandbox "$(version_body "${v2}")")"; then
    acc_expect "a durable version starts after its sandbox ended" "a=one b=two " "$(work_files "${child}")"
    kill_sandbox "${child}" > /dev/null
  else
    acc_fail "a create from a durable version of an ended sandbox was not served: $(head -c 300 "${last}")"
  fi
  status="$(create "$(version_body "${v4}")")"
  status_is "one that was not durable ended with it: 404" 404 "${status}"
  status="$(amend_version "${id}" "${v1}" du-amend-1 '{"expires_after_secs":3600,"labels":{"step":"one"}}')"
  status_is "more time for a version of the ended sandbox answers 200" 200 "${status}"
  acc_expect "with its new label" "durable one" "$(field durability) $(field labels.step)"
  status="$(amend_version "${id}" "${v3}" du-amend-3 '{"expires_after_secs":1}')"
  status_is "an end in one second answers 200" 200 "${status}"
  sleep 2
  status="$(create "$(version_body "${v3}")")"
  status_is "a version past its end starts nothing" 404 "${status}"
  status="$(MC_KEY=du-delete-2 versions_call DELETE "${id}" "/${v2}")"
  status_is "a delete of a version of the ended sandbox answers 200" 200 "${status}"
  status="$(create "$(version_body "${v2}")")"
  status_is "and it starts nothing any more" 404 "${status}"
  if (( nodes > 1 )); then section_lost_versions "${v1}"; fi
}

tenant_versions() { # <query>: sequence:state of each version the tenant's list answers, newest first
  api GET "/v1/disk-versions?limit=1000&$1" > /dev/null
  jpy "${last}" '" ".join("{}:{}".format(v["version"]["sequence"], v["state"]) for v in d["versions"]) if "versions" in d else "unanswered"'
}
tenant_versions_are() { [[ "$(tenant_versions "$1")" == "$2" ]]; } # <query> <list>
tenant_version() { # <method> <version id> [body]: a call by the version's ID alone; the status
  api "$1" "/v1/disk-versions/$2" "${3-}"
}
create_answers() { # <body> <status>: whether a create answers it now
  [[ "$(create "$1")" == "$2" ]]
}

# The loss of a node: its three processes die, and its operator retires it. What was durable starts
# on the other node and is deleted there; what was not is lost, and the tenant's list says so.
section_lost_versions() { # <a durable version>
  local id child status k other local_version durable i held
  if ! id="$(new_sandbox "$(version_body "$1")")"; then
    acc_fail "the sandbox whose node is lost was not served: $(head -c 300 "${last}")"
    return
  fi
  k="$(owner_index "${id}")"
  other="$(next_node "${k}")"
  take_version "${id}" lv-take-1 '{"labels":{"step":"local"}}' > /dev/null
  local_version="$(field id)"
  guest_writes "${id}" /work/b two > /dev/null
  take_version "${id}" lv-take-2 '{"durable":true,"labels":{"step":"kept"}}' > /dev/null
  durable="$(field id)"
  check "the tenant's list has both within 60 s, one of them durable" \
    mc_until 60 tenant_versions_are "sandbox_id=${id}" "1:durable 0:local"
  acc_expect "a label finds the one that has it, in whatever sandbox" "1:durable" "$(tenant_versions "label=step%3Dkept")"
  status="$(tenant_version GET "${local_version}")"
  status_is "a version is read by its ID alone" 200 "${status}"
  acc_expect "with its sandbox" "${id}" "$(field sandbox_id)"
  status="$(api GET /v1/disk-version-usage)"
  status_is "the usage of the disk versions answers 200" 200 "${status}"
  held="$(jpy "${last}" "sum(1 for v in d.get('disks', []) if v['sandbox_id'] == '${id}' and v['held_bytes'] > 0)")"
  acc_expect "it has a row for the sandbox" 1 "${held}"

  kill -KILL "$(pid_of "$(node_stem "$k")")" "$(pid_of "$(node_stem "$k")-net")" "$(pid_of "$(node_stem "$k")-remote")" 2>/dev/null
  acc_note "${node_ids[k]} is lost: its three processes are killed"
  for i in 1 2; do
    status="$(create_retried "$(version_body "${durable}")" 90)"
    if ! status_is "create ${i} from a durable version of the lost node is served" 201 "${status}"; then
      continue
    fi
    child="$(field sandbox_id)"
    acc_expect "it runs on the other node" "${other}" "$(owner_index "${child}")"
    acc_expect "and its disk is the version's" "a=one b=two " "$(work_files "${child}")"
    kill_sandbox "${child}" > /dev/null
  done
  status="$(MC_KEY=lv-delete-early tenant_version DELETE "${durable}")"
  status_is "while nobody retired the node a delete answers 503" 503 "${status}"

  status="$(store_call "${secrets}/store-admin-token" DELETE "/internal/v1/registry/nodes/${node_ids[k]}/incarnations/${node_uids[k]}?confirm=true")"
  status_is "the lost node is retired" 200 "${status}"
  acc_expect "the list says what is lost and what is not" "1:durable 0:lost" "$(tenant_versions "sandbox_id=${id}")"
  acc_expect "and finds the lost ones by their state" "0:lost" "$(tenant_versions "sandbox_id=${id}&state=lost")"
  check "a create from the lost version answers 404 once the API server knows of it" \
    mc_until 60 create_answers "$(version_body "${local_version}")" 404
  status="$(MC_KEY=lv-delete-1 tenant_version DELETE "${durable}")"
  status_is "a delete of the durable version answers 200" 200 "${status}"
  acc_expect "with the version as it was" "durable kept" "$(field durability) $(field labels.step)"
  acc_expect "the list says that it ended" "1:ended 0:lost" "$(tenant_versions "sandbox_id=${id}")"
  status="$(create "$(version_body "${durable}")")"
  status_is "and it starts nothing any more" 404 "${status}"
  status="$(MC_KEY=lv-delete-2 tenant_version DELETE "${durable}")"
  status_is "a second delete answers 404" 404 "${status}"
  # The remote process of the lost node left the devices of its guests: the next one gives them back.
  start_remote "$k"
}

section_disk_versions() {
  acc_note "disk versions: a data disk in a cell of ${nodes} nodes, ${version_creates} creates from one version"
  local id status k v1 v2 v3 again page cursor seen i child at paused
  local disk=',"data_disk":{"path":"/work","size_gib":1},"disk_versions":{"rules":{"keep_last_count":5}}'
  status="$(create "$(boot_body "" "" ',"data_disk":{"path":"/work","size_gib":9}')")"
  status_is "a data disk above the tenant's 8 GiB answers 400" 400 "${status}"
  status="$(create "$(boot_body "" "" ',"disk_versions":{"rules":{"keep_last_count":5}}')")"
  status_is "rules of disk versions without a data disk answer 400" 400 "${status}"
  if ! id="$(new_sandbox "$(boot_body "" "" "${disk}")")"; then
    acc_fail "the sandbox with a data disk was not served: $(head -c 300 "${last}")"
    return
  fi
  k="$(owner_index "${id}")"
  status="$(versions_call GET "${id}")"
  status_is "the list of a new sandbox answers 200" 200 "${status}"
  acc_expect "it has no version, and the rules of its create" "0 5" \
    "$(jpy "${last}" "f'{len(d[\"versions\"])} {d[\"rules\"][\"keep_last_count\"]}'")"
  status="$(create "$(boot_body "" "" ',"data_disk":{"path":"/work","size_gib":1}')" "${work}/dv-default.json")"
  if [[ "${status}" == 201 ]]; then
    child="$(jv "${work}/dv-default.json" sandbox_id)"
    versions_call GET "${child}" > /dev/null
    acc_expect "a data disk without rules keeps the tenant's 30 versions" 30 "$(field rules.keep_last_count)"
    kill_sandbox "${child}" > /dev/null
  else
    acc_fail "a data disk without rules was not served: ${status} $(head -c 300 "${work}/dv-default.json")"
  fi

  # Three versions, one take sent twice.
  acc_expect "the guest writes its data disk" "one" "$(guest_writes "${id}" /work/a one | tr -d '\r')"
  status="$(take_version "${id}" dv-take-1 '{"labels":{"step":"one"},"keep":true}')"
  status_is "a take answers 201" 201 "${status}" || { kill_sandbox "${id}" > /dev/null; return; }
  v1="$(field id)"
  acc_expect "the version is marked and labelled" "true one" "$(field keep) $(field labels.step)"
  guest_writes "${id}" /work/b two > /dev/null
  take_version "${id}" dv-take-1 '{"labels":{"step":"one"},"keep":true}' > /dev/null
  again="$(field id)"
  acc_expect "the same take sent again answers the same version" "${v1}" "${again}"
  acc_expect "and cut no second one" "0" "$(listed_versions "${id}")"
  status="$(take_version "${id}" dv-take-1 '{"labels":{"step":"other"}}')"
  status_is "the key of a take with another body answers 409" 409 "${status}"
  status="$(take_version "${id}" dv-take-2)"
  status_is "a second take answers 201" 201 "${status}"
  v2="$(field id)"

  # Pages of one, with a take in between: each version once, the new one included.
  versions_call GET "${id}" "?limit=1" > /dev/null
  seen="$(jpy "${last}" '" ".join(str(v["sequence"]) for v in d["versions"])')"
  cursor="$(field next_cursor)"
  guest_writes "${id}" /work/c three > /dev/null
  status="$(take_version "${id}" dv-take-3)"
  status_is "a take between two pages answers 201" 201 "${status}"
  v3="$(field id)"
  for (( i = 0; i < 8 && ${#cursor} > 0; i++ )); do
    versions_call GET "${id}" "?limit=1&cursor=${cursor}" > /dev/null
    page="$(jpy "${last}" '" ".join(str(v["sequence"]) for v in d["versions"])')"
    seen="${seen}${page:+ ${page}}"
    cursor="$(field next_cursor)"
  done
  acc_expect "the pages name each version once, and the one taken in between" "0 1 2" "${seen}"

  # Creates from the first version: each on the version's node, with the disk as it was then.
  for (( i = 1; i <= version_creates; i++ )); do
    if ! child="$(new_sandbox "$(version_body "${v1}")")"; then
      acc_fail "create ${i} from the first version was not served: $(head -c 300 "${last}")"
      continue
    fi
    at="$(owner_index "${child}")"
    acc_expect "create ${i} from the first version runs on the version's node" "${k}" "${at}"
    acc_expect "its disk is the first version's" "a=one " "$(work_files "${child}")"
    if (( i == 1 )); then
      guest_writes "${child}" /work/a changed > /dev/null
      acc_expect "a write of the clone leaves the source's disk alone" "a=one b=two c=three " "$(work_files "${id}")"
    fi
    kill_sandbox "${child}" > /dev/null
  done
  acc_expect "the clones took no version of the source" "0 1 2" "$(listed_versions "${id}")"

  # New rules replace the old: the newest one stays, and the marked one.
  status="$(MC_KEY=dv-rules-1 versions_call PUT "${id}" /rules '{"keep_last_count":1}')"
  status_is "new rules answer 200" 200 "${status}"
  check "under a count of 1 the marked version and the newest stay" mc_until 30 versions_are "${id}" "0 2"
  status="$(create "$(version_body "${v2}")")"
  status_is "a create from the version the rules dropped answers 404" 404 "${status}"
  acc_expect "its refusal is coded not_found" not_found "$(field code)"
  status="$(MC_KEY=dv-delete-1 versions_call DELETE "${id}" "/${v1}")"
  status_is "a delete of the marked version answers 200" 200 "${status}"
  status="$(MC_KEY=dv-amend-1 versions_call PATCH "${id}" "/${v1}" '{"keep":false}')"
  status_is "a change of the deleted version answers 404" 404 "${status}"
  status="$(versions_call GET "$(other_id "${id}")")"
  status_is "the versions of a sandbox that does not exist answer 404" 404 "${status}"

  # The calls that would leave the disk out are refused, and the sandbox runs on.
  status="$(pause "${id}")"
  status_is "a pause that the tenant's policy archives answers 409" 409 "${status}"
  acc_expect "its refusal names the pause that keeps the disk" true \
    "$(jpy "${last}" '"node_local" in d.get("message", "")')"
  status="$(pause "${id}" '{"kind":"filesystem_only","retention":"node_local"}')"
  status_is "a pause to the disks alone answers 409" 409 "${status}"
  status="$(api POST "/v1/sandboxes/${id}:fork" '{"count":1}')"
  status_is "a fork answers 409" 409 "${status}"
  status="$(migrate "${id}" "${node_ids[$(next_node "${k}")]}")"
  status_is "a move to the other node answers 409" 409 "${status}"
  acc_expect "after the refusals the sandbox runs, on its node" "running ${k}" "$(state_of "${id}") $(owner_index "${id}")"

  # A pause to memory on the node keeps the disk and the versions.
  status="$(pause "${id}" '{"retention":"node_local"}')"
  status_is "a pause to memory on the node answers 200" 200 "${status}"
  status="$(take_version "${id}" dv-take-paused)"
  status_is "a take of a paused sandbox answers 409" 409 "${status}"
  acc_expect "the list of a paused sandbox answers the one that is left" "2" "$(listed_versions "${id}")"
  if paused="$(new_sandbox "$(version_body "${v3}")")"; then
    acc_expect "a create from the paused sandbox's version runs on its node" "${k}" "$(owner_index "${paused}")"
    acc_expect "its disk is the third version's" "a=one b=two c=three " "$(work_files "${paused}")"
    kill_sandbox "${paused}" > /dev/null
  else
    acc_fail "a create from the paused sandbox's version was not served: $(head -c 300 "${last}")"
  fi
  status="$(resume "${id}")"
  status_is "the resume answers 200" 200 "${status}"
  acc_expect "after the resume the disk is as it was" "a=one b=two c=three " "$(work_files "${id}")"
  status="$(take_version "${id}" dv-take-4)"
  status_is "a take after the resume answers 201" 201 "${status}"
  acc_expect "its number follows the last, the dropped ones not given again" 3 "$(field sequence)"

  section_root_versions

  # The versions end with their sandbox.
  status="$(kill_sandbox "${id}")"
  status_is "the kill answers 200" 200 "${status}"
  status="$(create "$(version_body "${v3}")")"
  status_is "a create from a version of the ended sandbox answers 404" 404 "${status}"
  acc_expect "the message says why a version may be gone" true \
    "$(jpy "${last}" '"its sandbox ended" in d.get("message", "")')"

  # Only now: beside the sandbox above, one node of this drill has no room for two of these.
  section_both_versions
  section_durable_versions
}

# ---------------------------------------------------------------------------------------------
# --android-oci: a node of Android guests beside one of Linux guests.

# shellcheck source=scripts/managed-cell-android.sh
source scripts/managed-cell-android.sh

# ---------------------------------------------------------------------------------------------
# The run: the first create and the node's own snapshot with one node, the other nodes join, then
# either one mode that ends the run or the default path.

# The first node alone: the first create lands on it, and the restores of the startup snapshot it
# builds are placed on it.
live_nodes=1
section_first_create
section_snapshot_source
section_dns_restore
section_recorded_restore

live_nodes="${nodes}"
(( join_warmed )) && live_nodes=$(( nodes - 1 ))
for (( k = 1; k < nodes; k++ )); do
  # Under --join-warmed the last node joins after the warm drill, in its section.
  (( join_warmed && k == nodes - 1 )) && continue
  start_node "$k"
done
(( nodes > 1 )) && acc_note "the cell has ${nodes} nodes: ${node_ids[*]}"

# A mode runs from the cell as it stands now and ends the run; the teardown (on EXIT) records
# the result.
if (( migration || warm || e2b || fault || burst || host_loss || replicas_drill || store_drill || lifecycle || renewals || disk_versions || android )); then
  export_cell
  if (( migration )); then
    section_migration
  elif (( warm )); then
    sub_drill --warm scripts/managed-cell-warm-acceptance.sh
    quota_reconciled_again
    section_tools_release
    (( join_warmed )) && section_join_warmed
    (( toolkit_measure )) && section_toolkit_measure
  elif (( e2b )); then
    sub_drill --e2b scripts/managed-cell-e2b-acceptance.sh
    e2b_inline_archived_resume
  elif (( fault )); then
    sub_drill --fault scripts/managed-cell-fault-acceptance.sh
  elif (( burst )); then
    # The bursts count the cell's room from none, so the first sandbox is ended before they start.
    status="$(kill_sandbox "${first}")"
    status_is "the first sandbox is ended so the bursts start from none" 200 "${status}"
    sub_drill --burst scripts/managed-cell-burst-acceptance.sh "${placement[@]/#/--placement=}"
  elif (( host_loss )); then
    sub_drill --host-loss scripts/replica-acceptance.sh
  elif (( replicas_drill )); then
    section_replicas
  elif (( store_drill )); then
    section_store_drill
  elif (( lifecycle )); then
    section_lifecycle_races
  elif (( renewals )); then
    section_renewals
  elif (( disk_versions )); then
    section_disk_versions
  elif (( android )); then
    section_android
  fi
  exit 0
fi

# The default path.
(( collection_skipped )) && acc_skip "the collection: it runs on one node, and this cell has ${nodes}"
section_recorded_after_end
section_silent_node
section_tag_twice
section_tickets
section_public_path
section_control_restart
section_node_restart_plane_down
section_rotation
section_net_grace
section_net_unit_restart
section_lifecycle
section_vcpu_resize
section_memory_grow
section_memory_burst
section_paused_relief
section_collection
section_memory_shrink
section_first_reads
section_metrics
section_kill
# The teardown (on EXIT) stops the cell and prints the result.
