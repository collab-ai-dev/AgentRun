#!/usr/bin/env bash
# The cold cell: restores of checkpoints from an object-store origin by a node that never held them.
#
# Two AgentRun nodes on one host, each on a native plane of its own (its own address plan and its
# own range of the host's marks, so neither reclaims the other's jails):
#   - the producer makes every checkpoint and publishes it;
#   - the consumer restores it from the origin it never saw it in;
#   - with --cycles 2, a third, the cycler, restores the producer's archive (paged, since it never
#     held it), has that guest read its working set back and archives it again, so the checkpoint
#     the consumer restores carries what a restored guest read rather than what it was handed. The
#     cycler never plays back, so what it records is what its guest read.
#
# The origin is MinIO in a container on a docker network of its own, pinned to one NUMA node with
# a memory limit so its page cache cannot hide its disk, its link shaped with netem. With
# --origin-endpoint it is a store that already runs, whose link is its own.
#
# For every cell of the matrix (rootfs source x realization x memory backend x guest size x round
# trip x loss) it starts a fresh store, shapes its link, runs agentrun-bench-origin-restore and keeps
# its report under cells/. The tables are populations.tsv (one row a cell) and fetch.tsv (the
# consumer's read path, from scripts/fetch-counters.py).
#
# Measurements on a shared host are worthless beside another tenant's work, so before each cell a
# quiet-host gate must pass twice, 30 s apart, and every 2 s while the cell runs other nodes and VMMs
# are sampled: a cell that ran beside them is marked NOT QUIET.
#
# The script runs with `set -uo pipefail` and deliberately WITHOUT `set -e`: a failed cell is
# recorded and the next one runs. Adding `set -e` would let one bad cell end a whole night's matrix.
set -uo pipefail
export LC_ALL=C
export NO_COLOR=1
cd "$(dirname "$0")/.." || exit 2
repo=${PWD}
# shellcheck source=scripts/acceptance-env.sh
source scripts/acceptance-env.sh
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh

usage() {
  cat >&2 <<'EOF'
usage: scripts/origin-populations.sh --image FILE --mount DIR \
         (--firecracker BINARY | --cloud-hypervisor BINARY) --kernel VMLINUX --tools IMAGE \
         (--rootfs IMAGE | --root-manifest FILE) \
         --probe-v4 HOST:PORT --probe-v6 [ADDR]:PORT --dns-resolver ADDR:PORT [options]

The run
  --image FILE                 scratch filesystem image to create; must not exist
  --mount DIR                  where it is mounted: at most 14 bytes (the deepest pager socket is
                               built under it and a unix socket path holds 107 bytes)
  --size SIZE                  scratch size [80G]
  --scratch-fs ext4|xfs        scratch filesystem [ext4]; xfs turns on the nodes' reflinks
  --report-dir DIR             [a new /tmp/origin-populations.XXXXXX]
  --port-base PORT             ten loopback ports from here [2903, moved 1000 a claimed slot]
  --no-build                   use the release binaries as they are
  --prepare-host               make the VMM accounts and the userfaultfd grant (agentrund --setup-host)
  --cloud-hypervisor-kernel F  the Cloud Hypervisor guest kernel (same as --kernel)
  --disk-gib N                 the template disk's size [4]
  --template-cache DIR         keep the rootfs's overlay root here across runs, keyed by its bytes

The matrix (each a comma-separated list)
  --rootfs-sources LIST        image | remote [image,remote] (also --rootfs-source)
  --rootfs-realizations LIST   served | assembled | any [any] (also --realization): what a
                               restore lets the node realize the root as; a remote source is
                               always served, so any is served there
  --memory-backends LIST       device [device] (also --memory-backend)
  --mem-mib LIST               guest sizes [4096]
  --rtt-ms LIST                the store link's round trip [1,5,25]
  --loss-percent LIST          loss on the store's responses [0,0.1]

The guest and its fills
  --vcpus N  --vcpus-max N  --mem-max-mib N  --mem-resize-mode MODE  --resize-after-restore
  --fill-memory-mib N          [half the guest, at most 1024]
  --fill-disk-mib N            [16]
  --fill-wait-secs N           [900]

The burst
  --concurrency N              restores at once in each sample [1]
  --checkpoints N              restore i restores archive i mod N [the burst's width]
  --same-checkpoint            --checkpoints 1
  --make-concurrency N  --late-settle-secs N
  --warmup N                   bursts run and not reported [1]
  --samples N                  bursts reported [30]
  --predistribute LEVEL        none | head | hot | full [none]
  --predistribute-wait-secs N
  --flat-disk / --no-flat-disk the consumer holds each archive's disk laid out [on with full]
  --flat-memory                the consumer holds each archive's memory as a flat image [off]
  --hot-memory-cap-mib N  --hot-disk-cap-mib N   the hot level's cap (one node setting: they agree)
  --hot-budget-gib N           the hot level's budget [node default]
  --hydration-max-gib N        [node default]
  --skip-burst-read-back       a burst ends when its last restore answers
  --connect-in-burst           each restore opens its connection as it is sent
  --before-burst CMD           run CMD before each burst
  --drop-caches-before-burst   write back every relevant filesystem and drop the page cache first
  --disk-reread  --probe-tail-secs N
  --push-fence N               the fence before the first cell; advanced by one each cell [0]
  --max-concurrent-restores N  the consumer's bound [1024]; a burst wider than it is refused

Playback
  --playback MODE              off | newest_generation | recorded | recorded_or_newest [recorded_or_newest]
  --rootfs-playback BOOL       [true]
  --playback-install MODE      source | true | false [source]
  --prefetch-pages N           the pager's span [0: the node's]
  --readahead-pages N          how wide a memory fault reads [the node file's]
  --hedge on|off  --update-size auto|on|off
  --stream-readahead on|off    a source stream reads ahead (also --readahead-stream)
  --stream-max-window-bytes N  a source stream's widest window (also --window-kib N)

The producer, placed creates and the application arm
  --producer-start boot|startup  [boot]; startup needs --predistribute none
  --snapshot-mode MODE         soft-dirty | anon | full [soft-dirty; anon on Cloud Hypervisor]
  --placed-creates [N]         after the burst, N creates through the consumer's placement
                               channel [the burst's width]
  --placed-base flat|full|hot|head  --placed-template NAME  --registered-template NAME
  --registered-tenant NAME  --producer-probe-template [NAME]  --template-start JSON
  --producer-holds-whole       (also --aio-producer-holds-whole)
  --producer-builds-unfilled   (also --aio-producer-builds-unfilled)
  --aio DIR                    the application templates: a kit scripts/lab/kit-app-templates.sh
                               made, or the All-in-One image's OCI layout, from which the run
                               makes the kit under the scratch; sources aio-templates.sh
  --aio-templates N  --aio-data-mib N  --aio-ready-secs N  --aio-build-settle-secs N
  --dev-shm-mib N              the kit made from a layout: its count [20], each business's data
                               [50], readiness [300], settle [60] and /dev/shm [2048]
  --aio-producer-configured    the producer's node file declares the application templates too
  --aio-template NAME          [biz-0]
  --usable-timeout-secs N

Cycles, warm, outages and captures
  --cycles N
  --cycler-memory BACKEND      what serves the cycler, which makes the checkpoint [the cell's]
  --warm-restore
  --warm-burst [N]             each burst takes from N guests [its width] the consumer stocked of
                               its pushed checkpoints (needs --predistribute)
  --warm-outage                a warm burst whose stock is held across a kill of the remote process
  --remote-kill                the consumer's remote process is killed and started again
  --remote-restart [SIGNAL]    the same, ended by SIGNAL [KILL]
  --remote-cpus LIST           the consumer's remote process alone runs on these CPUs
  --remote-malloc-conf CONF    the consumer's remote process runs under MALLOC_CONF=CONF
  --control-kill  --restart-fresh  --restarts N
  --verify-disk-outage  --verify-flat-outage  --verify-missing-outage  --verify-control-outage
  --outage-creates [N]         local creates while the remote process is down [1]
  --outage-cgroup DIR  --local-template NAME  --publish-beside-mib N
  --cold-captures N  --capture-mode MODE  --capture-cgroup DIR  --capture-consumer-cgroup DIR
  --verify-empty-base  --verify-recapture

The origin and the store
  --origin-endpoint URL  --origin-region R [us-east-1]  --origin-bucket B
  --origin-prefix P [agentrun-pop/]  (also --origin-prefix-base)
  --origin-addressing path|virtual_host
  --fetch-config FILE  --source-profile NAME  --peers [on|off]
  --store-image IMAGE [quay.io/minio/minio:latest]  --store-numa N [1]  --store-cpus LIST [the NUMA node's]
  --store-memory SIZE [8g]  --store-tmpfs [SIZE]  --store-dir DIR [<mount>/store]
  --grow-connections N         descriptors the store and its proxy grow to before a burst [4096]

Nodes
  --node-dir NODE=DIR          a node's whole state on its own disk
  --node-disk NODE=DIR[,DIR...] more data disks for a node
  --node-cpus NODE=LIST        pin a node's three processes and what they start
  --node-memory-gib NODE=N     shrink a node's apparent host
  --node-setting NODE:TABLE.KEY=VALUE
  --remote-setting KEY=V  --remote-memory-setting KEY=V  --pool-setting KEY=V   (the consumer's)
  --background-budget N        the remote process's background requests (remote.background_budget)
  --device-queues N            each memory device's queues (remote_memory.device_queues)
  --maintenance-secs N         the read path's maintenance pass (remote_block.maintenance_interval_secs)
  --memory-compression C       lz4 | zstd:N | none: what a memory generation is encoded with
  --jail-stock LOW[,HIGH]      network slots kept ready (pool.slot)
  --process-pool LOW[,HIGH]    VMM processes kept ready (pool.process)
  --prefault-threads N  --prefault-threads-node N  --ublk-copy MODE  --ublk-batch MODE

Observation
  --trace                      foreground latency of the consumer's VMMs from outside the processes,
                               every fault and read (trace-latency.sh): trace.tsv
  --memory                     the consumer's memory once a second (host-memory.sh): memory.tsv
  --host-memory                every node's, and the bench's own host-memory reading
  --remote-cpu-command CMD

The quiet host
  --quiet-wait-secs N          how long a cell waits for a quiet host [3600]
  --max-load N [40]  --max-qemu N [2]
  --perf-flag FILE             raised while a cell measures, dropped as it ends
  --no-quiet-gate              a private host: cells are labelled unchecked
EOF
  exit 2
}

# ---- defaults ---------------------------------------------------------------------------------
image=""; mount_dir=""; size=80G; scratch_fs=${ACC_SCRATCH_FS:-ext4}; report_dir=""; port_base=""
no_build=0; prepare_host=0; disk_gib=4; template_cache=""
firecracker=${AGENTRUN_FIRECRACKER:-}; cloud_hypervisor=""; kernel=${AGENTRUN_KERNEL:-}
tools=${AGENTRUN_TOOLS:-}; rootfs=""; root_manifest=""
probe_v4=${AGENTRUN_PROBE_V4:-}; probe_v6=${AGENTRUN_PROBE_V6:-}; dns_resolver=${AGENTRUN_DNS_RESOLVER:-}
# The reference matrix: both rootfs sources, any realization, three round trips and two losses.
rootfs_sources=(image remote); realizations=(any); memory_backends=(device); mem_sizes=(4096)
rtts=(1 5 25); losses=(0 0.1)
vcpus=""; vcpus_max=""; mem_max_mib=""; mem_resize_mode=""; resize_after_restore=0
fill_memory_mib=""; fill_disk_mib=16; fill_wait_secs=900
concurrency=1; checkpoints=""; make_concurrency=""; warmup=1; samples=30; late_settle_secs=""
predistribute=none; predistribute_wait_secs=""; flat_disk=""; flat_memory=0
hot_memory_cap_mib=""; hot_disk_cap_mib=""; hot_budget_gib=""; hydration_max_gib=""
skip_burst_read_back=0; connect_in_burst=0; before_burst=""; drop_caches=0; disk_reread=0
probe_tail_secs=""; push_fence=0; max_concurrent_restores=""
playback=recorded_or_newest; rootfs_playback=true; playback_install=source; prefetch_pages=0
readahead_pages=""; hedge=""; readahead_stream=""; window_kib=""; stream_max_window=""; update_size=""
producer_start=boot; snapshot_mode=""; placed_creates=0; placed_base=""; placed_template=""
registered_template=""; registered_tenant=""; producer_probe_template=0; producer_holds_whole=0
placed_count=""; probe_template=acceptance
producer_builds_unfilled=0; template_start=""; aio_dir=""; aio_template=biz-0; usable_timeout_secs=""
aio_templates=""; aio_data_mib=""; aio_ready_secs=""; aio_settle_secs=""; dev_shm_mib=""
aio_producer_configured=0
cycles=1; cycler_memory=""; warm_restore=0; warm_burst=""; warm_outage=0
remote_kill=0; remote_signal=KILL; remote_cpus=""; remote_malloc_conf=""
control_kill=0; restart_fresh=0; restarts=""; verify_disk_outage=0; verify_control_outage=0
verify_flat_outage=0; verify_missing_outage=0; outage_creates=0; outage_cgroup=""; local_template=""
publish_beside_mib=""; cold_captures=0; capture_mode=""; capture_cgroup=""; capture_consumer_cgroup=""
verify_empty_base=0; verify_recapture=0
origin_endpoint=""; origin_region=us-east-1; origin_bucket=""
origin_prefix_base=agentrun-pop/; origin_addressing=path
fetch_config=""; source_profile=""; peers=0
background_budget=""; device_queues=""; maintenance_secs=""; memory_compression=""
jail_stock=""; process_pool=""
store_image=${AGENTRUN_STORE_IMAGE:-quay.io/minio/minio:latest}; store_numa=1; store_cpus=""; store_memory=8g
store_tmpfs=0; store_tmpfs_size=16g; store_dir=""; grow_connections=4096
prefault_threads=""; prefault_threads_node=""; ublk_copy=""; ublk_batch=""
trace=0; memory=0; host_memory=0; remote_cpu_command=""
quiet_wait_secs=3600; max_load=40; max_qemu=2; perf_flag=${AGENTRUN_PERF_FLAG:-}; quiet_gate=1
declare -A node_dir_of=() node_disks_of=() node_cpus_of=() node_memory_gib_of=()
node_settings=(); remote_settings=(); remote_memory_settings=(); pool_settings=()

# ---- arguments --------------------------------------------------------------------------------
op_need() { [[ $# -ge 2 && -n $2 && $2 != --* ]] || { echo "$1 needs a value" >&2; usage; }; }
op_list() { local IFS=,; read -r -a "$1" <<< "$2"; }
op_pair() { # <flag> <NODE=VALUE>: NODE must be one of the three nodes
  [[ $2 =~ ^(producer|consumer|cycler)=(.+)$ ]] || { echo "$1 takes NODE=VALUE with NODE producer, consumer or cycler" >&2; usage; }
}

while (( $# > 0 )); do
  case $1 in
    -h|--help) usage ;;
    --image) op_need "$@"; image=$2; shift 2 ;;
    --mount) op_need "$@"; mount_dir=${2%/}; shift 2 ;;
    --size) op_need "$@"; size=$2; shift 2 ;;
    --scratch-fs) op_need "$@"; scratch_fs=$2; shift 2 ;;
    --report-dir) op_need "$@"; report_dir=$2; shift 2 ;;
    --port-base) op_need "$@"; port_base=$2; shift 2 ;;
    --no-build) no_build=1; shift ;;
    --prepare-host) prepare_host=1; shift ;;
    --firecracker) op_need "$@"; firecracker=$2; shift 2 ;;
    --cloud-hypervisor) op_need "$@"; cloud_hypervisor=$2; shift 2 ;;
    --kernel|--cloud-hypervisor-kernel) op_need "$@"; kernel=$2; shift 2 ;;
    --tools) op_need "$@"; tools=$2; shift 2 ;;
    --rootfs) op_need "$@"; rootfs=$2; shift 2 ;;
    --root-manifest) op_need "$@"; root_manifest=$2; shift 2 ;;
    --disk-gib) op_need "$@"; disk_gib=$2; shift 2 ;;
    --probe-v4) op_need "$@"; probe_v4=$2; shift 2 ;;
    --probe-v6) op_need "$@"; probe_v6=$2; shift 2 ;;
    --dns-resolver) op_need "$@"; dns_resolver=$2; shift 2 ;;
    --template-cache) op_need "$@"; template_cache=${2%/}; shift 2 ;;
    --rootfs-source|--rootfs-sources) op_need "$@"; op_list rootfs_sources "$2"; shift 2 ;;
    --realization|--rootfs-realizations) op_need "$@"; op_list realizations "$2"; shift 2 ;;
    --memory-backend|--memory-backends) op_need "$@"; op_list memory_backends "$2"; shift 2 ;;
    --mem-mib) op_need "$@"; op_list mem_sizes "$2"; shift 2 ;;
    --rtt-ms) op_need "$@"; op_list rtts "$2"; shift 2 ;;
    --loss-percent) op_need "$@"; op_list losses "$2"; shift 2 ;;
    --vcpus) op_need "$@"; vcpus=$2; shift 2 ;;
    --vcpus-max) op_need "$@"; vcpus_max=$2; shift 2 ;;
    --mem-max-mib) op_need "$@"; mem_max_mib=$2; shift 2 ;;
    --mem-resize-mode) op_need "$@"; mem_resize_mode=$2; shift 2 ;;
    --resize-after-restore) resize_after_restore=1; shift ;;
    --fill-memory-mib) op_need "$@"; fill_memory_mib=$2; shift 2 ;;
    --fill-disk-mib) op_need "$@"; fill_disk_mib=$2; shift 2 ;;
    --fill-wait-secs) op_need "$@"; fill_wait_secs=$2; shift 2 ;;
    --concurrency) op_need "$@"; concurrency=$2; shift 2 ;;
    --checkpoints) op_need "$@"; checkpoints=$2; shift 2 ;;
    --same-checkpoint) checkpoints=1; shift ;;
    --make-concurrency) op_need "$@"; make_concurrency=$2; shift 2 ;;
    --warmup) op_need "$@"; warmup=$2; shift 2 ;;
    --samples) op_need "$@"; samples=$2; shift 2 ;;
    --late-settle-secs) op_need "$@"; late_settle_secs=$2; shift 2 ;;
    --predistribute) op_need "$@"; predistribute=$2; shift 2 ;;
    --predistribute-wait-secs) op_need "$@"; predistribute_wait_secs=$2; shift 2 ;;
    --flat-disk) flat_disk=on; shift ;;
    --no-flat-disk) flat_disk=off; shift ;;
    --flat-memory) flat_memory=1; shift ;;
    --hot-memory-cap-mib) op_need "$@"; hot_memory_cap_mib=$2; shift 2 ;;
    --hot-disk-cap-mib) op_need "$@"; hot_disk_cap_mib=$2; shift 2 ;;
    --hot-budget-gib) op_need "$@"; hot_budget_gib=$2; shift 2 ;;
    --hydration-max-gib) op_need "$@"; hydration_max_gib=$2; shift 2 ;;
    --skip-burst-read-back) skip_burst_read_back=1; shift ;;
    --connect-in-burst) connect_in_burst=1; shift ;;
    --before-burst) op_need "$@"; before_burst=$2; shift 2 ;;
    --drop-caches-before-burst) drop_caches=1; shift ;;
    --disk-reread) disk_reread=1; shift ;;
    --probe-tail-secs) op_need "$@"; probe_tail_secs=$2; shift 2 ;;
    --push-fence) op_need "$@"; push_fence=$2; shift 2 ;;
    --max-concurrent-restores) op_need "$@"; max_concurrent_restores=$2; shift 2 ;;
    --playback) op_need "$@"; playback=$2; shift 2 ;;
    --rootfs-playback) op_need "$@"; rootfs_playback=$2; shift 2 ;;
    --playback-install) op_need "$@"; playback_install=$2; shift 2 ;;
    --prefetch-pages) op_need "$@"; prefetch_pages=$2; shift 2 ;;
    --readahead-pages) op_need "$@"; readahead_pages=$2; shift 2 ;;
    --hedge) op_need "$@"; hedge=$2; shift 2 ;;
    --readahead-stream|--stream-readahead) op_need "$@"; readahead_stream=$2; shift 2 ;;
    --window-kib) op_need "$@"; window_kib=$2; shift 2 ;;
    --stream-max-window-bytes) op_need "$@"; stream_max_window=$2; shift 2 ;;
    --update-size) op_need "$@"; update_size=$2; shift 2 ;;
    --producer-start) op_need "$@"; producer_start=$2; shift 2 ;;
    --snapshot-mode) op_need "$@"; snapshot_mode=$2; shift 2 ;;
    --placed-creates)
      placed_creates=1
      if [[ $# -ge 2 && $2 =~ ^[1-9][0-9]*$ ]]; then placed_count=$2; shift; fi
      shift ;;
    --placed-base) op_need "$@"; placed_base=$2; shift 2 ;;
    --placed-template) op_need "$@"; placed_template=$2; shift 2 ;;
    --registered-template) op_need "$@"; registered_template=$2; shift 2 ;;
    --registered-tenant) op_need "$@"; registered_tenant=$2; shift 2 ;;
    --producer-probe-template)
      producer_probe_template=1
      if [[ $# -ge 2 && -n $2 && $2 != -* ]]; then probe_template=$2; shift; fi
      shift ;;
    --producer-holds-whole|--aio-producer-holds-whole) producer_holds_whole=1; shift ;;
    --producer-builds-unfilled|--aio-producer-builds-unfilled) producer_builds_unfilled=1; shift ;;
    --template-start) op_need "$@"; template_start=$2; shift 2 ;;
    --aio) op_need "$@"; aio_dir=${2%/}; shift 2 ;;
    --aio-template) op_need "$@"; aio_template=$2; shift 2 ;;
    --aio-templates) op_need "$@"; aio_templates=$2; shift 2 ;;
    --aio-data-mib) op_need "$@"; aio_data_mib=$2; shift 2 ;;
    --aio-ready-secs) op_need "$@"; aio_ready_secs=$2; shift 2 ;;
    --aio-build-settle-secs) op_need "$@"; aio_settle_secs=$2; shift 2 ;;
    --dev-shm-mib) op_need "$@"; dev_shm_mib=$2; shift 2 ;;
    --aio-producer-configured) aio_producer_configured=1; shift ;;
    --usable-timeout-secs) op_need "$@"; usable_timeout_secs=$2; shift 2 ;;
    --cycles) op_need "$@"; cycles=$2; shift 2 ;;
    --cycler-memory) op_need "$@"; cycler_memory=$2; shift 2 ;;
    --warm-restore) warm_restore=1; shift ;;
    --warm-burst)
      warm_burst=on
      if [[ $# -ge 2 && $2 =~ ^[0-9]+$ ]]; then warm_burst=$2; shift; fi
      shift ;;
    # The warm outage is a restart of the remote process under the stock: it kills as --remote-kill.
    --warm-outage) warm_outage=1; remote_kill=1; shift ;;
    --remote-kill) remote_kill=1; shift ;;
    --remote-restart)
      remote_kill=1
      if [[ $# -ge 2 && $2 =~ ^(SIG)?[A-Za-z0-9]+$ && $2 != --* ]]; then remote_signal=${2#SIG}; shift; fi
      shift ;;
    --remote-cpus) op_need "$@"; remote_cpus=$2; shift 2 ;;
    --remote-malloc-conf) op_need "$@"; remote_malloc_conf=$2; shift 2 ;;
    --control-kill) control_kill=1; shift ;;
    --restart-fresh) restart_fresh=1; shift ;;
    --restarts) op_need "$@"; restarts=$2; shift 2 ;;
    --verify-disk-outage) verify_disk_outage=1; shift ;;
    --verify-flat-outage) verify_flat_outage=1; shift ;;
    --verify-missing-outage) verify_missing_outage=1; shift ;;
    --verify-control-outage) verify_control_outage=1; shift ;;
    --outage-creates)
      outage_creates=1
      if [[ $# -ge 2 && $2 =~ ^[1-9][0-9]*$ ]]; then outage_creates=$2; shift; fi
      shift ;;
    --outage-cgroup) op_need "$@"; outage_cgroup=$2; shift 2 ;;
    --local-template) op_need "$@"; local_template=$2; shift 2 ;;
    --publish-beside-mib) op_need "$@"; publish_beside_mib=$2; shift 2 ;;
    --cold-captures) op_need "$@"; cold_captures=$2; shift 2 ;;
    --capture-mode) op_need "$@"; capture_mode=$2; shift 2 ;;
    --capture-cgroup) op_need "$@"; capture_cgroup=$2; shift 2 ;;
    --capture-consumer-cgroup) op_need "$@"; capture_consumer_cgroup=$2; shift 2 ;;
    --verify-empty-base) verify_empty_base=1; shift ;;
    --verify-recapture) verify_recapture=1; shift ;;
    --origin-endpoint) op_need "$@"; origin_endpoint=${2%/}; shift 2 ;;
    --origin-region) op_need "$@"; origin_region=$2; shift 2 ;;
    --origin-bucket) op_need "$@"; origin_bucket=$2; shift 2 ;;
    --origin-prefix-base|--origin-prefix) op_need "$@"; origin_prefix_base=$2; shift 2 ;;
    --origin-addressing) op_need "$@"; origin_addressing=$2; shift 2 ;;
    --fetch-config) op_need "$@"; fetch_config=$2; shift 2 ;;
    --source-profile) op_need "$@"; source_profile=$2; shift 2 ;;
    --peers)
      peers=1
      if [[ $# -ge 2 && $2 =~ ^(on|off|true|false)$ ]]; then [[ $2 == on || $2 == true ]] || peers=0; shift; fi
      shift ;;
    --background-budget) op_need "$@"; background_budget=$2; shift 2 ;;
    --device-queues) op_need "$@"; device_queues=$2; shift 2 ;;
    --maintenance-secs) op_need "$@"; maintenance_secs=$2; shift 2 ;;
    --memory-compression) op_need "$@"; memory_compression=$2; shift 2 ;;
    --jail-stock) op_need "$@"; jail_stock=$2; shift 2 ;;
    --process-pool) op_need "$@"; process_pool=$2; shift 2 ;;
    --store-image) op_need "$@"; store_image=$2; shift 2 ;;
    --store-numa) op_need "$@"; store_numa=$2; shift 2 ;;
    --store-cpus) op_need "$@"; store_cpus=$2; shift 2 ;;
    --store-memory) op_need "$@"; store_memory=$2; shift 2 ;;
    --store-tmpfs)
      store_tmpfs=1
      if [[ $# -ge 2 && $2 =~ ^[0-9]+[kKmMgG]?$ ]]; then store_tmpfs_size=$2; shift; fi
      shift ;;
    --store-dir) op_need "$@"; store_dir=${2%/}; shift 2 ;;
    --grow-connections) op_need "$@"; grow_connections=$2; shift 2 ;;
    --node-dir) op_need "$@"; op_pair "$1" "$2"; node_dir_of[${2%%=*}]=${2#*=}; shift 2 ;;
    --node-disk) op_need "$@"; op_pair "$1" "$2"; node_disks_of[${2%%=*}]=${2#*=}; shift 2 ;;
    --node-cpus) op_need "$@"; op_pair "$1" "$2"; node_cpus_of[${2%%=*}]=${2#*=}; shift 2 ;;
    --node-memory-gib) op_need "$@"; op_pair "$1" "$2"; node_memory_gib_of[${2%%=*}]=${2#*=}; shift 2 ;;
    --node-setting)
      op_need "$@"
      [[ $2 =~ ^(producer|consumer|cycler):([a-z0-9_.]+)\.([a-z0-9_]+)=(.*)$ ]] \
        || { echo "--node-setting takes NODE:TABLE.KEY=VALUE" >&2; usage; }
      node_settings+=("$2"); shift 2 ;;
    --remote-setting) op_need "$@"; [[ $2 == ?*=* ]] || usage; remote_settings+=("$2"); shift 2 ;;
    --remote-memory-setting) op_need "$@"; [[ $2 == ?*=* ]] || usage; remote_memory_settings+=("$2"); shift 2 ;;
    --pool-setting) op_need "$@"; [[ $2 == ?*=* ]] || usage; pool_settings+=("$2"); shift 2 ;;
    --prefault-threads) op_need "$@"; prefault_threads=$2; shift 2 ;;
    --prefault-threads-node) op_need "$@"; prefault_threads_node=$2; shift 2 ;;
    --ublk-copy) op_need "$@"; ublk_copy=$2; shift 2 ;;
    --ublk-batch) op_need "$@"; ublk_batch=$2; shift 2 ;;
    --trace) trace=1; shift ;;
    --memory) memory=1; shift ;;
    --host-memory) host_memory=1; shift ;;
    --remote-cpu-command) op_need "$@"; remote_cpu_command=$2; shift 2 ;;
    --quiet-wait-secs) op_need "$@"; quiet_wait_secs=$2; shift 2 ;;
    --max-load) op_need "$@"; max_load=$2; shift 2 ;;
    --max-qemu) op_need "$@"; max_qemu=$2; shift 2 ;;
    --perf-flag) op_need "$@"; perf_flag=$2; shift 2 ;;
    --no-quiet-gate) quiet_gate=0; shift ;;
    *) echo "unknown argument: $1" >&2; usage ;;
  esac
done

# ---- the nodes and their planes ----------------------------------------------------------------
# Start order: the producer, then the cycler when a checkpoint goes round more than once, then the
# consumer. Each takes a native plane of the run's claim: its position in this list.
if [[ ${cycles} =~ ^[0-9]+$ ]] && (( cycles > 1 )); then
  nodes=(producer cycler consumer)
else
  nodes=(producer consumer)
fi
# Several drills share a host only through claimed planes: wait for a run of free ones.
acc_slot_claim "${#nodes[@]}"
[[ -n ${port_base} ]] || port_base=$(acc_slot_port 2903)

# ---- the arguments' form -----------------------------------------------------------------------
op_usage_error() { echo "origin-populations.sh: $*" >&2; usage; }
op_number() { # <flag> <value> [min]: a whole number of at least min (default 0)
  [[ $2 =~ ^[0-9]+$ ]] && (( $2 >= ${3:-0} )) || op_usage_error "$1 takes a whole number$( (( ${3:-0} > 0 )) && echo " of at least ${3}")"
}
op_one_of() { # <flag> <value> <allowed...>
  local flag=$1 value=$2 allowed
  shift 2
  for allowed in "$@"; do [[ ${value} == "${allowed}" ]] && return 0; done
  op_usage_error "${flag} takes one of: $*"
}

[[ -n ${image} ]] || op_usage_error "--image is required"
[[ -n ${mount_dir} ]] || op_usage_error "--mount is required"
[[ -n ${tools} ]] || op_usage_error "--tools is required"
[[ -n ${kernel} ]] || op_usage_error "--kernel is required"
[[ -n ${probe_v4} ]] || op_usage_error "--probe-v4 is required"
[[ -n ${probe_v6} ]] || op_usage_error "--probe-v6 is required"
[[ -n ${dns_resolver} ]] || op_usage_error "--dns-resolver is required"
if [[ -n ${cloud_hypervisor} && -n ${firecracker} && ${firecracker} != "${AGENTRUN_FIRECRACKER:-}" ]]; then
  op_usage_error "--firecracker and --cloud-hypervisor name two VMMs; a run measures one"
fi
if [[ -n ${cloud_hypervisor} ]]; then
  vmm_backend=cloud-hv
else
  [[ -n ${firecracker} ]] || op_usage_error "--firecracker or --cloud-hypervisor is required"
  vmm_backend=firecracker
fi
if [[ -n ${rootfs} && -n ${root_manifest} ]]; then op_usage_error "--rootfs and --root-manifest name two roots"; fi
if [[ -z ${rootfs} && -z ${root_manifest} ]]; then
  rootfs=${AGENTRUN_ROOTFS:-}
  [[ -n ${rootfs} ]] || op_usage_error "--rootfs or --root-manifest is required"
fi
# The deepest socket a node binds is a memory backing's pager socket, built under the mount: a unix
# socket path holds 107 bytes, and a longer mount makes the node refuse its own pager socket far
# from the cause.
[[ ${mount_dir} == /* ]] || op_usage_error "--mount must be an absolute path"
(( ${#mount_dir} <= 14 )) || op_usage_error "--mount ${mount_dir} is ${#mount_dir} bytes; at most 14 (its pager sockets would pass 107 bytes)"
[[ ${port_base} =~ ^[0-9]+$ ]] && (( port_base > 0 && port_base + 9 < 65536 )) \
  || op_usage_error "--port-base must be a positive number that leaves ten ports below 65536"
op_one_of --scratch-fs "${scratch_fs}" ext4 xfs
for value in "${rootfs_sources[@]}"; do op_one_of --rootfs-source "${value}" image remote; done
for value in "${realizations[@]}"; do op_one_of --rootfs-realizations "${value}" served assembled any; done
for value in "${mem_sizes[@]}"; do op_number --mem-mib "${value}" 128; done
for value in "${rtts[@]}"; do [[ ${value} =~ ^[0-9]+(\.[0-9]+)?$ ]] || op_usage_error "--rtt-ms takes milliseconds"; done
for value in "${losses[@]}"; do [[ ${value} =~ ^[0-9]+(\.[0-9]+)?$ ]] || op_usage_error "--loss-percent takes a percentage"; done
(( ${#rootfs_sources[@]} && ${#realizations[@]} && ${#memory_backends[@]} && ${#mem_sizes[@]} && ${#rtts[@]} && ${#losses[@]} )) \
  || op_usage_error "every matrix list needs at least one value"
op_number --concurrency "${concurrency}" 1
op_number --cycles "${cycles}" 1
op_number --fill-disk-mib "${fill_disk_mib}"
op_number --push-fence "${push_fence}"
op_number --disk-gib "${disk_gib}" 1
op_number --prefetch-pages "${prefetch_pages}"
op_number --grow-connections "${grow_connections}"
op_number --quiet-wait-secs "${quiet_wait_secs}"
op_number --max-qemu "${max_qemu}"
op_number --store-numa "${store_numa}"
[[ ${max_load} =~ ^[0-9]+(\.[0-9]+)?$ ]] || op_usage_error "--max-load takes a number"
op_one_of --predistribute "${predistribute}" none head hot full
op_one_of --playback "${playback}" off newest_generation recorded recorded_or_newest
op_one_of --rootfs-playback "${rootfs_playback}" true false
op_one_of --playback-install "${playback_install}" source true false
op_one_of --producer-start "${producer_start}" boot startup
op_one_of --origin-addressing "${origin_addressing}" path virtual_host
[[ -z ${hedge} ]] || op_one_of --hedge "${hedge}" on off
[[ -z ${update_size} ]] || op_one_of --update-size "${update_size}" auto on off
[[ -z ${placed_base} ]] || op_one_of --placed-base "${placed_base}" flat full hot head
[[ -z ${snapshot_mode} ]] || op_one_of --snapshot-mode "${snapshot_mode}" soft-dirty anon full
for value in fill_memory_mib vcpus vcpus_max mem_max_mib make_concurrency warmup samples late_settle_secs \
  predistribute_wait_secs hot_memory_cap_mib hot_disk_cap_mib hot_budget_gib hydration_max_gib probe_tail_secs \
  max_concurrent_restores readahead_pages window_kib restarts publish_beside_mib cold_captures \
  fill_wait_secs usable_timeout_secs aio_templates aio_data_mib aio_ready_secs dev_shm_mib \
  background_budget device_queues maintenance_secs prefault_threads prefault_threads_node; do
  [[ -z ${!value} ]] || op_number "--${value//_/-}" "${!value}"
done
[[ -z ${aio_settle_secs} ]] || op_number --aio-build-settle-secs "${aio_settle_secs}"
[[ -z ${stream_max_window} ]] || op_number --stream-max-window-bytes "${stream_max_window}" 1
[[ -z ${stream_max_window} || -z ${window_kib} ]] \
  || op_usage_error "--stream-max-window-bytes and --window-kib name one setting (remote_read.stream.max_window_bytes)"
[[ -z ${window_kib} ]] || stream_max_window=$(( window_kib * 1024 ))
[[ -z ${readahead_stream} ]] || op_one_of --stream-readahead "${readahead_stream}" on off true false
case ${readahead_stream} in true) readahead_stream=on ;; false) readahead_stream=off ;; esac
for value in jail_stock process_pool; do
  [[ -z ${!value} || ${!value} =~ ^[0-9]+(,[0-9]+)?$ ]] || op_usage_error "--${value//_/-} takes LOW or LOW,HIGH"
done
case ${memory_compression} in
  ""|lz4|none) ;;
  zstd) memory_compression=zstd:1 ;;
  zstd:[0-9]|zstd:1[0-9]|zstd:2[0-2]) ;;
  *) op_usage_error "--memory-compression takes lz4, none or zstd:N (N from 1 to 22)" ;;
esac
kill -l "${remote_signal}" > /dev/null 2>&1 || op_usage_error "--remote-restart names no signal: ${remote_signal}"
[[ -z ${template_cache} ]] || template_cache=$(realpath -m "${template_cache}")
[[ -z ${remote_cpus} ]] || [[ ${remote_cpus} =~ ^[0-9]+(-[0-9]+)?(,[0-9]+(-[0-9]+)?)*$ ]] \
  || op_usage_error "--remote-cpus takes a CPU list such as 0-3,8"
# The flat images the push asks the consumer to hold are laid out from what --predistribute full
# holds; the burst waits for what is asked.
[[ -n ${flat_disk} ]] || { [[ ${predistribute} == full ]] && flat_disk=on || flat_disk=off; }
[[ ${flat_disk} == off || ${predistribute} == full ]] \
  || op_usage_error "--flat-disk asks a disk laid out from every layer --predistribute full holds"
(( ! flat_memory )) || [[ ${predistribute} == full ]] \
  || op_usage_error "--flat-memory asks memory decoded from every generation --predistribute full holds"
[[ -n ${checkpoints} ]] || checkpoints=${concurrency}
op_number --checkpoints "${checkpoints}" 1
(( checkpoints <= concurrency )) || op_usage_error "--checkpoints must be between one and the burst's width"
[[ ${producer_start} == boot || ${predistribute} == none ]] \
  || op_usage_error "--producer-start startup restores layers over one published base, which needs --predistribute none"
# AgentRun caps the hot level of a chain with one setting, so the two caps must agree.
if [[ -n ${hot_memory_cap_mib} && -n ${hot_disk_cap_mib} && ${hot_memory_cap_mib} != "${hot_disk_cap_mib}" ]]; then
  op_usage_error "--hot-memory-cap-mib and --hot-disk-cap-mib are one node setting (hydration.hot_cap_bytes): given together they must agree"
fi
hot_cap_mib=${hot_memory_cap_mib:-${hot_disk_cap_mib}}
restores_bound=${max_concurrent_restores:-1024}
(( concurrency <= restores_bound )) \
  || op_usage_error "--concurrency ${concurrency} is wider than the consumer's ${restores_bound} concurrent restores: give --max-concurrent-restores, or the restores past it are refused"
if (( resize_after_restore )) && [[ -z ${mem_max_mib} || ${mem_resize_mode} != grow-and-shrink ]]; then
  op_usage_error "--resize-after-restore needs --mem-max-mib and --mem-resize-mode grow-and-shrink"
fi
aio_layout=""
if [[ -n ${aio_dir} ]]; then
  # The application arm's usable figures follow the creates of a placed burst.
  placed_creates=1
  # An OCI layout (the All-in-One image's) becomes the kit once the image tools are built; a kit
  # made already is taken as it is, and the knobs of its making do not apply to it.
  if [[ -f ${aio_dir}/index.json && -f ${aio_dir}/oci-layout ]]; then
    aio_layout=${aio_dir}
  elif [[ -n ${aio_templates}${aio_data_mib}${aio_ready_secs}${aio_settle_secs}${dev_shm_mib} ]]; then
    op_usage_error "--aio-templates, --aio-data-mib, --aio-ready-secs, --aio-build-settle-secs and --dev-shm-mib make the kit from an OCI layout; ${aio_dir} is no layout"
  fi
elif [[ -n ${aio_templates}${aio_data_mib}${aio_ready_secs}${aio_settle_secs}${dev_shm_mib} ]] || (( aio_producer_configured )); then
  op_usage_error "the application templates' knobs need --aio"
fi
if [[ -n ${placed_template}${registered_template}${template_start} ]] && (( ! placed_creates )); then
  op_usage_error "--placed-template, --registered-template, --template-start and --aio-usable follow the creates of --placed-creates"
fi
(( placed_creates )) && [[ -z ${placed_base} ]] && placed_base=flat
if [[ -n ${origin_endpoint} ]]; then
  [[ -n ${origin_bucket} ]] || op_usage_error "--origin-endpoint needs --origin-bucket"
  [[ -z ${origin_prefix_base} || ${origin_prefix_base} == */ ]] || op_usage_error "--origin-prefix-base must be empty or end in /"
  [[ -n ${AWS_ACCESS_KEY_ID:-} && -n ${AWS_SECRET_ACCESS_KEY:-} ]] \
    || op_usage_error "--origin-endpoint reads its credentials from AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY"
fi
for value in "${!node_dir_of[@]}" "${!node_disks_of[@]}" "${!node_cpus_of[@]}"; do
  [[ " ${nodes[*]} " == *" ${value} "* ]] || op_usage_error "${value} is not a node of this run (${nodes[*]})"
done
[[ -z ${snapshot_mode} ]] && { [[ ${vmm_backend} == cloud-hv ]] && snapshot_mode=anon || snapshot_mode=soft-dirty; }
[[ ${vmm_backend} == firecracker || ${snapshot_mode} != soft-dirty ]] \
  || op_usage_error "Cloud Hypervisor captures with --snapshot-mode anon or full, not soft-dirty"
[[ -n ${report_dir} ]] || report_dir=$(mktemp -d /tmp/origin-populations.XXXXXX)
# The arguments' form is checked; nothing has been read yet.
acc_args_checked

# ---- small helpers -----------------------------------------------------------------------------
op_q() { # a TOML basic string
  local s=${1//\\/\\\\}
  s=${s//\"/\\\"}
  printf '"%s"' "${s}"
}
op_qlist() { # a TOML array of basic strings
  local out="[" sep="" value
  for value in "$@"; do out+="${sep}$(op_q "${value}")"; sep=", "; done
  printf '%s]' "${out}"
}
op_literal() { # a value given on the command line as TOML: kept when it reads as one, else quoted
  if [[ $1 =~ ^(-?[0-9][0-9_.eE+-]*|true|false|\".*\"|\'.*\'|\[.*\]|\{.*\})$ ]]; then
    printf '%s' "$1"
  else
    op_q "$1"
  fi
}
op_toml_get() { # <file> <table> <key>: one value of a TOML file, printed bare (strings unquoted)
  python3 -I - "$@" <<'PY'
import sys, tomllib
path, table, key = sys.argv[1:4]
with open(path, "rb") as handle:
    doc = tomllib.load(handle)
for part in table.split("."):
    doc = doc.get(part, {}) if isinstance(doc, dict) else {}
value = doc.get(key) if isinstance(doc, dict) else None
if value is None:
    sys.exit(1)
print(str(value).lower() if isinstance(value, bool) else value)
PY
}
op_stock() { # <file> <table> <LOW[,HIGH]|empty> <the example's high>: a stock's low and high marks
  local file=$1 table=$2 low high
  [[ -n $3 ]] || return 0
  low=${3%%,*}
  if [[ $3 == *,* ]]; then high=${3#*,}; else high=$(( low > $4 ? low : $4 )); fi
  (( high >= low )) || acc_die "${table}: a high mark of ${high} below the low ${low}"
  acc_toml_set "${file}" "${table}" low_watermark "${low}"
  acc_toml_set "${file}" "${table}" high_watermark "${high}"
}
op_aio_kit_check() { # the application templates' kit holds what the run reads of it
  acc_require_file "--aio's template list" "${aio_dir}/templates.json"
  acc_require_file "--aio's node tables" "${aio_dir}/templates-${vmm_backend}.toml"
  acc_require_file "--aio's settle table" "${aio_dir}/settle.toml"
  jq -e --arg name "${aio_template}" '.templates[] | select(.name == $name) | .id' "${aio_dir}/templates.json" > /dev/null \
    || acc_die "--aio-template ${aio_template} is none of ${aio_dir}/templates.json's"
}
op_table_present() { # <file> <table>: whether `[table]` stands in the file
  grep -qxF "[$2]" "$1"
}
op_tail() { # <file> [lines]: the last lines of a log on one line
  tail -n "${2:-3}" "$1" 2>/dev/null | tr '\n' ' ' | sed 's/  */ /g'
}
op_random_hex() { # <bytes>
  od -An -N"$1" -tx1 /dev/urandom | tr -d ' \n'
}
cpu_count() { # <cpu list>: how many CPUs a list such as 0-3,8,10-11 names. An AgentRun node counts
  # the CPUs it may run on as the host's logical CPUs, so the pin is what sizes it.
  local IFS=, part count=0 first last
  for part in $1; do
    if [[ ${part} =~ ^([0-9]+)-([0-9]+)$ ]]; then
      first=${BASH_REMATCH[1]}; last=${BASH_REMATCH[2]}
      (( count += last - first + 1 ))
    elif [[ ${part} =~ ^[0-9]+$ ]]; then
      (( count += 1 ))
    fi
  done
  echo "${count}"
}
op_disk_dirs() { # <node>: the node's further data disks, as bound on the scratch
  local IFS=, dir i=0
  [[ -n ${node_disks_of[$1]:-} ]] || return 0
  for dir in ${node_disks_of[$1]}; do
    i=$((i + 1))
    echo "${mount_dir}/$1-disk${i}"
  done
}
hydration_list() { # <node>: the node's hydration directories, its own first, then each disk's
  local disk
  echo "${mount_dir}/$1/hydrated"
  while read -r disk; do [[ -n ${disk} ]] && echo "${disk}/hydrated"; done < <(op_disk_dirs "$1")
}
op_data_dirs() { # <node>: the node's data directories, its own first, then each disk's
  local disk
  echo "${mount_dir}/$1/data"
  while read -r disk; do [[ -n ${disk} ]] && echo "${disk}/data"; done < <(op_disk_dirs "$1")
}
op_api_port() { # <node>
  case $1 in producer) echo "${port_base}" ;; consumer) echo $((port_base + 2)) ;; cycler) echo $((port_base + 4)) ;; esac
}
op_ingress_port() { # <node>
  case $1 in producer) echo $((port_base + 1)) ;; consumer) echo $((port_base + 3)) ;; cycler) echo $((port_base + 5)) ;; esac
}
op_range_port() { # <node>: the range provider a peer reads from
  case $1 in producer) echo $((port_base + 8)) ;; consumer) echo $((port_base + 9)) ;; *) echo "" ;; esac
}
op_remote_pid() { # <node>: the node's remote process, as the lock of its run directory names it
  local run="${mount_dir}/$1/run" pid
  pid=$(fuser "${run}/remote.lock" 2>/dev/null | tr -s ' ' '\n' | grep -E '^[0-9]+$' | head -n 1)
  if [[ -z ${pid} && -n ${remote_metrics[$1]:-} ]]; then
    pid=$(ss -ltnpH "sport = :${remote_metrics[$1]##*:}" 2>/dev/null | grep -oE 'pid=[0-9]+' | head -n 1 | cut -d= -f2)
  fi
  echo "${pid}"
}
op_control_pid() { # <node>: the process listening on the node's API port
  ss -ltnpH "sport = :$(op_api_port "$1")" 2>/dev/null | grep -oE 'pid=[0-9]+' | head -n 1 | cut -d= -f2
}

# ---- run-wide names ----------------------------------------------------------------------------
declare -A incarnation=() node_id=() remote_metrics=() net_metrics=() started=()
config_dir="${mount_dir}/config"
secrets_dir="${mount_dir}/secrets"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"
bench="${bin}/agentrun-bench-origin-restore"
placement_domain=origin-cell
run_tag=$(op_random_hex 6)
store_name="ar-origin-${run_tag}"
store_net="ar-origin-${run_tag}"
store_port=$((port_base + 7))
store_pid=""
store_cell=""
[[ -n ${store_dir} ]] || store_dir="${mount_dir}/store"
origin_id="cells-${run_tag}"
if [[ -n ${origin_endpoint} ]]; then
  store_endpoint=${origin_endpoint}
  store_region=${origin_region}
  store_bucket=${origin_bucket}
  # Everything this run writes to a store it does not own sits under a prefix of its own, which
  # external-origin-clean.py accepts and nothing else.
  store_prefix="${origin_prefix_base}run-$(date -u +%Y%m%dT%H%M%SZ)-$(op_random_hex 8)/"
  store_addressing=${origin_addressing}
else
  store_endpoint="http://127.0.0.1:${store_port}"
  store_region=us-east-1
  store_bucket=agentrun-cells
  store_prefix=""
  store_addressing=path
fi
nodes_source=""
tables_written=0
quiet_sampler_pid=""
observer_tag=""; observer_traced=0; observer_sampled=()
perf_flag_ours=0
first_remote_start_s=""
cells_run=0
unported_backends=" "

# ---- the node files ----------------------------------------------------------------------------
op_provision_identity() { # <node>: the node's own credentials; one secret is one identity
  local secrets="${secrets_dir}/$1" name
  mkdir -p "${secrets}" && chmod 0700 "${secrets}" || acc_die "cannot make ${secrets}"
  for name in admin-token control-token tenant-token ingress-forwarding-key; do
    # 32 random bytes as unpadded base64url, which is what every credential file here holds: a
    # forwarding key in hex is refused.
    [[ -s ${secrets}/${name} ]] || acc_secret "${secrets}/${name}"
  done
}

origin_block() { # <file>: the cell's store as the node's origin
  cat >> "$1" <<EOF

# The cell's store: every node of the run publishes to it and restores from it.
[artifact_storage.origin]
kind = "s3"
id = $(op_q "${origin_id}")
endpoint = $(op_q "${store_endpoint}")
region = $(op_q "${store_region}")
bucket = $(op_q "${store_bucket}")
prefix = $(op_q "${store_prefix}")
addressing = $(op_q "${store_addressing}")
credentials = { kind = "file", path = $(op_q "${secrets_dir}/origin-credentials.json") }
EOF
}

op_volume_of() { # <node>: the mount the node's own state lies on
  if [[ -n ${node_dir_of[$1]:-} ]]; then echo "${mount_dir}/$1"; else echo "${mount_dir}"; fi
}

node_config() { # <node> <rootfs source>: the node's file, from the example by editing keys
  local node=$1 source=$2 index file dir secrets entry table key value
  local -a data=() hydrated=() disks=()
  index=$(acc_index_of "${node}" "${nodes[@]}")
  file="${config_dir}/${node}.toml"
  dir="${mount_dir}/${node}"
  secrets="${secrets_dir}/${node}"
  mapfile -t data < <(op_data_dirs "${node}")
  mapfile -t hydrated < <(hydration_list "${node}")
  mapfile -t disks < <(op_disk_dirs "${node}")
  mkdir -p "${dir}/run" "${dir}/artifacts" "${data[@]}" "${hydrated[@]}" || acc_die "cannot make the ${node}'s directories"
  cp deploy/agentrund.example.toml "${file}" || acc_die "cannot copy deploy/agentrund.example.toml to ${file}"

  # What a copy of the example must not carry: its template names a root this node lacks, its
  # listeners' identities are files this run has none of, its tenants and volumes are another
  # host's, and its origin is a directory where this cell's is the store.
  acc_toml_drop "${file}" template.artifacts
  acc_toml_drop "${file}" tls
  acc_toml_drop "${file}" network.ingress.tls
  acc_toml_drop "${file}" auth.tenants
  acc_toml_drop "${file}" capacity.disk.volumes
  acc_toml_drop "${file}" artifact_storage.origin
  [[ -z ${aio_dir} ]] || acc_toml_drop "${file}" template.startup_settle

  # Directories: the system directory, then the data directories, the node's own first and then
  # each disk's, so its VM deltas, hydrated objects and templates' data spread over every disk.
  acc_node_dirs "${file}" "${dir}" "${disks[@]}"
  acc_toml_set "${file}" node system_dir "$(op_q "${dir}")"
  acc_toml_set "${file}" node data_dirs "$(op_qlist "${data[@]}")"
  acc_toml_set "${file}" node run_dir "$(op_q "${dir}/run")"
  # A restore names the incarnation of the node it is sent to.
  acc_toml_set "${file}" node instance_uid "$(op_q "${incarnation[${node}]}")"
  acc_toml_set "${file}" node placement_domain "$(op_q "${placement_domain}")"
  if [[ ${node} == consumer ]]; then
    acc_toml_set "${file}" node max_concurrent_restores "${restores_bound}"
    acc_toml_set "${file}" node max_sandboxes "$(( concurrency * 2 > 2048 ? concurrency * 2 : 2048 ))"
    acc_toml_set "${file}" admission max_network_slots "$(( concurrency + 64 > 2048 ? concurrency + 64 : 2048 ))"
    if (( placed_creates )); then
      # The burst is sent over the placement channel, as a scheduler replica sends it.
      acc_toml_set "${file}" node fact_listen "$(op_q "127.0.0.1:$((port_base + 6))")"
      acc_toml_set "${file}" node fact_transport '"loopback-cleartext"'
    fi
  else
    acc_toml_set "${file}" node max_concurrent_restores 1024
  fi

  # The control listener, on loopback without TLS.
  acc_toml_set "${file}" api listen "$(op_q "127.0.0.1:$(op_api_port "${node}")")"
  acc_toml_set "${file}" api advertise "$(op_q "127.0.0.1:$(op_api_port "${node}")")"
  acc_toml_set "${file}" api transport '"loopback-cleartext"'

  # The VMM pair, as verified and canonicalised, and the staged tools drive.
  acc_toml_set "${file}" vmm backend "$(op_q "${vmm_backend}")"
  acc_toml_set "${file}" vmm tools_drive "$(op_q "$(readlink -f "${ACC_TOOLS}")")"
  if [[ ${vmm_backend} == cloud-hv ]]; then
    op_table_present "${file}" vmm.cloud_hv || printf '\n[vmm.cloud_hv]\n' >> "${file}"
    acc_toml_set "${file}" vmm.cloud_hv binary "$(op_q "${vmm_binary}")"
    acc_toml_set "${file}" vmm.cloud_hv kernel "$(op_q "${vmm_kernel}")"
  else
    acc_toml_set "${file}" vmm.firecracker binary "$(op_q "${vmm_binary}")"
    acc_toml_set "${file}" vmm.firecracker kernel "$(op_q "${vmm_kernel}")"
  fi
  acc_toml_set "${file}" snapshot mode "$(op_q "${snapshot_mode}")"
  acc_toml_set "${file}" artifact_storage root "$(op_q "${dir}/artifacts")"
  acc_toml_set "${file}" hydration dirs "$(op_qlist "${hydrated[@]}")"

  # The network: the shipped deny set, the node's own ingress, the run's resolver and probes.
  acc_toml_set "${file}" network deny_always_file "$(op_q "${config_dir}/deny.always")"
  acc_toml_set "${file}" network.ingress listen "$(op_q "127.0.0.1:$(op_ingress_port "${node}")")"
  acc_toml_set "${file}" network.ingress advertise "$(op_q "127.0.0.1:$(op_ingress_port "${node}")")"
  acc_toml_set "${file}" network.ingress transport '"loopback-cleartext"'
  acc_toml_set "${file}" network.ingress forwarded_metadata_key_file "$(op_q "${secrets}/ingress-forwarding-key")"
  acc_toml_set "${file}" network.native dns_resolver "$(op_q "${dns_resolver}")"
  acc_toml_set "${file}" network.audit file "$(op_q "${dir}/run/net/egress-audit.jsonl")"
  acc_toml_set "${file}" network.probes ipv4_endpoint "$(op_q "${probe_v4}")"
  acc_toml_set "${file}" network.probes ipv6_endpoint "$(op_q "${probe_v6}")"
  # Its plane (addresses, transit pools, marks, account and metrics ports) and its id.
  acc_native_plane "${file}" "${index}"
  acc_slot_node "${file}" "${node}"

  # The node's own provision identity: its bearers and its ticket key.
  acc_toml_set "${file}" auth admin_token_file "$(op_q "${secrets}/admin-token")"
  acc_toml_set "${file}" auth control_token_file "$(op_q "${secrets}/control-token")"
  acc_ticket_keys "${file}" "${secrets}"

  # The read path.
  acc_toml_set "${file}" remote_block sparse_cache_dir "$(op_q "${dir}/sparse-chunks")"
  acc_toml_set "${file}" remote_block serve_held_images "$([[ ${source} == remote ]] && echo true || echo false)"
  if (( peers )) && [[ -n $(op_range_port "${node}") ]]; then
    acc_toml_set "${file}" remote_block.range_provider enabled true
    acc_toml_set "${file}" remote_block.range_provider bind_addr "$(op_q "127.0.0.1:$(op_range_port "${node}")")"
  else
    acc_toml_set "${file}" remote_block.range_provider enabled false
  fi
  case ${node} in
    consumer)
      # The playback shape: what the consumer fetches behind a restored guest.
      acc_toml_set "${file}" remote_memory playback "$(op_q "${playback}")"
      acc_toml_set "${file}" remote_block playback "$([[ ${rootfs_playback} == true ]] && echo '"on"' || echo '"off"')"
      [[ ${playback_install} == source ]] || acc_toml_set "${file}" remote_memory playback_install "${playback_install}"
      acc_toml_set "${file}" remote_memory prefetch_pages "${prefetch_pages}"
      [[ -z ${hydration_max_gib} ]] || acc_toml_set "${file}" hydration max_bytes "$(( hydration_max_gib << 30 ))"
      [[ -z ${hot_cap_mib} ]] || acc_toml_set "${file}" hydration hot_cap_bytes "$(( hot_cap_mib << 20 ))"
      [[ -z ${hot_budget_gib} ]] || acc_toml_set "${file}" hydration hot_budget_bytes "$(( hot_budget_gib << 30 ))"
      ;;
    cycler)
      # The cycler never plays back, so what it records is what its guest read.
      acc_toml_set "${file}" remote_memory playback '"off"'
      acc_toml_set "${file}" remote_block playback '"off"'
      ;;
  esac
  if [[ ${node} != producer ]]; then
    [[ -z ${readahead_pages} ]] || acc_toml_set "${file}" remote memory_read_ahead_kib "$(( readahead_pages * 4 ))"
    [[ -z ${hedge} ]] || acc_toml_set "${file}" remote_read.hedge enabled "$([[ ${hedge} == on ]] && echo true || echo false)"
    [[ -z ${readahead_stream} ]] || acc_toml_set "${file}" remote_read.stream readahead "$([[ ${readahead_stream} == on ]] && echo true || echo false)"
    [[ -z ${stream_max_window} ]] || acc_toml_set "${file}" remote_read.stream max_window_bytes "${stream_max_window}"
    [[ -z ${update_size} ]] || acc_toml_set "${file}" pool.ublk update_size "$(op_q "${update_size}")"
    [[ -z ${background_budget} ]] || acc_toml_set "${file}" remote background_budget "${background_budget}"
    [[ -z ${device_queues} ]] || acc_toml_set "${file}" remote_memory device_queues "${device_queues}"
    [[ -z ${maintenance_secs} ]] || acc_toml_set "${file}" remote_block maintenance_interval_secs "${maintenance_secs}"
  fi
  # What a memory generation is encoded with, wherever one is captured.
  [[ -z ${memory_compression} ]] || acc_toml_set "${file}" snapshot memory_object_compression "$(op_q "${memory_compression}")"
  if [[ ${node} == consumer ]]; then
    # The stocks a burst takes from: network slots and VMM processes kept ready, the most each
    # grows to at least what is kept ready.
    op_stock "${file}" pool.slot "${jail_stock}" 2048
    op_stock "${file}" pool.process "${process_pool}" 2048
  fi
  if [[ ${node} == consumer ]]; then
    for entry in "${remote_settings[@]}"; do
      acc_toml_set "${file}" remote "${entry%%=*}" "$(op_literal "${entry#*=}")"
    done
    for entry in "${remote_memory_settings[@]}"; do
      acc_toml_set "${file}" remote_memory "${entry%%=*}" "$(op_literal "${entry#*=}")"
    done
    for entry in "${pool_settings[@]}"; do
      acc_toml_set "${file}" pool.ublk "${entry%%=*}" "$(op_literal "${entry#*=}")"
    done
  fi

  # The cell's store, the template's overlay root (its objects a complete-local origin beside its
  # manifest), the application templates, the tenant and the disks the node may sell.
  origin_block "${file}"
  acc_overlay_tables "${file}" acceptance
  # The application templates: the consumer's and the cycler's, and the producer's when asked.
  if [[ -n ${aio_dir} ]] && { [[ ${node} != producer ]] || (( aio_producer_configured )); }; then
    cat "${aio_dir}/templates-${vmm_backend}.toml" "${aio_dir}/settle.toml" >> "${file}" \
      || acc_die "cannot append the application templates' tables to ${file}"
  fi
  printf '\n[[auth.tenants]]\nname = "accept01"\ntoken_file = %s\n' "$(op_q "${secrets}/tenant-token")" >> "${file}"
  for value in "$(op_volume_of "${node}")" "${disks[@]}"; do
    printf '\n[[capacity.disk.volumes]]\nmount = %s\nrole = "sellable"\n' "$(op_q "${value}")" >> "${file}"
  done

  # One key of any table, last, so it wins.
  for entry in "${node_settings[@]}"; do
    [[ ${entry%%:*} == "${node}" ]] || continue
    entry=${entry#*:}
    table=${entry%%=*}; key=${table##*.}; table=${table%.*}; value=${entry#*=}
    acc_toml_set "${file}" "${table}" "${key}" "$(op_literal "${value}")"
  done

  acc_toml_valid "${file}" || acc_die "${file} does not parse as TOML"
  node_id[${node}]=$(op_toml_get "${file}" node node_id) || acc_die "${file} names no node id"
  remote_metrics[${node}]=$(op_toml_get "${file}" remote metrics_listen) || acc_die "${file} names no remote metrics listener"
  net_metrics[${node}]=$(op_toml_get "${file}" network metrics_listen) || net_metrics[${node}]=""
  # The names this node will make, recorded from its configuration before it starts, so the
  # teardown destroys them by name even when the node never came up.
  acc_node_record "${report_dir}/${node}.log" "${bin}/agentrund" --config "${file}"
  "${bin}/agentrund" --check --config "${file}" > "${report_dir}/check-${node}.log" 2>&1 \
    || acc_die "agentrund refuses the ${node}'s configuration: $(op_tail "${report_dir}/check-${node}.log" 2)"
}

# ---- starting and stopping the nodes -----------------------------------------------------------
op_node_start() { # <node>: a node is three processes, as its three systemd units are
  local node=$1 index file run port filter had_cpus=0 saved_cpus=""
  index=$(acc_index_of "${node}" "${nodes[@]}")
  file="${config_dir}/${node}.toml"
  run="${mount_dir}/${node}/run"
  port=$(op_api_port "${node}")
  # perf=debug is what makes each restore log its timed parts: without it a cell cannot be split
  # by phase.
  if [[ ${node} == consumer ]]; then filter="agentrun=info,warn,perf=debug"; else filter="agentrun=info,warn"; fi
  if [[ -n ${ACC_CPUS+x} ]]; then had_cpus=1; saved_cpus=${ACC_CPUS}; fi
  if [[ -n ${node_cpus_of[${node}]:-} ]]; then
    export ACC_CPUS=${node_cpus_of[${node}]}
    acc_note "${node} runs on CPUs ${ACC_CPUS}: $(cpu_count "${ACC_CPUS}") logical CPUs as it counts the host"
  fi
  [[ -n ${first_remote_start_s} ]] || first_remote_start_s=$(date +%s)
  started[${node}]=1
  # The consumer's remote process alone may run on CPUs of its own and under an allocator setting.
  if [[ ${node} == consumer ]] && [[ -n ${remote_cpus}${remote_malloc_conf} ]]; then
    ACC_CPUS=${remote_cpus:-${ACC_CPUS:-}} ACC_REMOTE_MALLOC_CONF=${remote_malloc_conf:-${ACC_REMOTE_MALLOC_CONF:-}} \
      acc_start_remote "${node}" "${report_dir}/${node}-remote.log" "${bin}/agentrund" "${file}" "${index}"
  else
    acc_start_remote "${node}" "${report_dir}/${node}-remote.log" "${bin}/agentrund" "${file}" "${index}"
  fi
  acc_wait_remote "${run}" "${node}-remote" 120 \
    || acc_die "the ${node}'s remote process did not serve: $(op_tail "${report_dir}/${node}-remote.log")"
  acc_start_net "${node}" "${report_dir}/${node}-net.log" "${bin}/agentrund" "${file}" "${index}"
  acc_wait_net "${run}" "${node}-net" 60 \
    || acc_die "the ${node}'s network process did not bind its channel: $(op_tail "${report_dir}/${node}-net.log")"
  acc_start_node "${node}" "${report_dir}/${node}.log" env RUST_LOG="${filter}" "${bin}/agentrund" --config "${file}"
  acc_wait_port "${port}" "${node}" 240 || acc_die "the ${node} did not listen on ${port}: $(op_tail "${report_dir}/${node}.log")"
  # Listening is not serving: until its inventory ends a node answers all but health with 503.
  acc_wait_ready "${port}" "${node}" 240 || acc_die "the ${node} did not become ready: $(op_tail "${report_dir}/${node}.log")"
  if (( had_cpus )); then export ACC_CPUS=${saved_cpus}; else unset ACC_CPUS; fi
}

op_nodes_start() { # <rootfs source>
  local node
  for node in "${nodes[@]}"; do op_node_start "${node}"; done
  nodes_source=$1
  if [[ $1 == image ]]; then
    # A node decodes a template's disk some time after it starts; a boot or an assembled restore
    # before that is served from the chain.
    for node in "${nodes[@]}"; do
      acc_wait_overlay_decoded "${report_dir}/${node}.log" \
        || acc_die "the ${node} did not decode the template's disk: $(op_tail "${report_dir}/${node}.log")"
    done
  fi
  acc_note "nodes serving: $(for node in "${nodes[@]}"; do printf '%s=%s ' "${node}" "${node_id[${node}]}"; done)"
}

op_stop_holders() { # <description> <pids...>: a process the bench restarted, which no record names
  local what=$1 pid waited=0
  shift
  (( $# )) || return 0
  kill -TERM "$@" 2>/dev/null
  while (( waited < 60 )); do
    for pid in "$@"; do kill -0 "${pid}" 2>/dev/null && break; pid=""; done
    [[ -z ${pid} ]] && return 0
    sleep 1; waited=$((waited + 1))
  done
  kill -KILL "$@" 2>/dev/null
  acc_fail "${what} (pids $*) ignored SIGTERM and was killed"
}

op_nodes_stop() { # the first half of the teardown, also used to restart the nodes
  local node name i order=() pids
  for (( i = ${#nodes[@]} - 1; i >= 0; i-- )); do
    [[ -n ${started[${nodes[i]}]:-} ]] && order+=("${nodes[i]}")
  done
  (( ${#order[@]} )) || return 0
  # The control processes first, checked: a node that ignores SIGTERM skips its own shutdown.
  for node in "${order[@]}"; do
    acc_stop_checked "${node}"
    pids=$(op_control_pid "${node}")
    [[ -z ${pids} ]] || op_stop_holders "the ${node}'s restarted control process" ${pids}
  done
  # Then anything still running from the scratch: guests outlive their node by design.
  acc_kill_on_scratch "${vmm_binary}"
  # Only once the guests are gone: close every backing, or the host keeps the started ublk
  # devices quiesced; then the remote and network processes.
  for node in "${order[@]}"; do
    acc_close_backings "${mount_dir}/${node}/run"
    acc_stop_checked "${node}-remote"
    pids=$(fuser "${mount_dir}/${node}/run/remote.lock" 2>/dev/null | tr -s ' ' '\n' | grep -E '^[0-9]+$')
    [[ -z ${pids} ]] || op_stop_holders "the ${node}'s restarted remote process" ${pids}
    acc_stop_checked "${node}-net"
  done
  for node in "${order[@]}"; do
    for name in "${node}" "${node}-remote" "${node}-net"; do acc_check_exit_log "${name}"; done
    unset "started[${node}]"
  done
}

op_nodes_restart() { # <rootfs source>: what serve_held_images says, a node reads once, at start
  local node
  acc_note "restarting the nodes for --rootfs-source $1"
  op_nodes_stop
  for node in "${nodes[@]}"; do node_config "${node}" "$1"; done
  op_nodes_start "$1"
}

# ---- the store ---------------------------------------------------------------------------------
op_store_cpus() { # the CPUs of the store's NUMA node, unless --store-cpus names others
  if [[ -n ${store_cpus} ]]; then echo "${store_cpus}"; else cat "/sys/devices/system/node/node${store_numa}/cpulist"; fi
}

op_bucket_create() { # a hand-signed SigV4 PUT, so no S3 client needs installing; 60 tries a second apart
  env OP_ACCESS="${store_user}" OP_SECRET="$(cat "${secrets_dir}/store-secret")" \
    python3 -I - "${store_endpoint}" "${store_region}" "${store_bucket}" >> "${report_dir}/bucket.log" 2>&1 <<'PY'
import datetime, hashlib, hmac, http.client, os, sys, time, urllib.parse

endpoint, region, bucket = sys.argv[1:4]
access, secret = os.environ["OP_ACCESS"], os.environ["OP_SECRET"]
url = urllib.parse.urlsplit(endpoint)
empty = hashlib.sha256(b"").hexdigest()


def sign(key, text):
    return hmac.new(key, text.encode(), hashlib.sha256).digest()


def put():
    now = datetime.datetime.now(datetime.timezone.utc)
    stamp, day = now.strftime("%Y%m%dT%H%M%SZ"), now.strftime("%Y%m%d")
    path = "/" + urllib.parse.quote(bucket, safe="")
    headers = {"host": url.netloc, "x-amz-content-sha256": empty, "x-amz-date": stamp}
    names = ";".join(sorted(headers))
    canonical = "\n".join(
        ["PUT", path, ""] + [f"{name}:{headers[name]}" for name in sorted(headers)] + ["", names, empty]
    )
    scope = f"{day}/{region}/s3/aws4_request"
    text = "\n".join(["AWS4-HMAC-SHA256", stamp, scope, hashlib.sha256(canonical.encode()).hexdigest()])
    key = sign(sign(sign(sign(("AWS4" + secret).encode(), day), region), "s3"), "aws4_request")
    signature = hmac.new(key, text.encode(), hashlib.sha256).hexdigest()
    headers["authorization"] = (
        f"AWS4-HMAC-SHA256 Credential={access}/{scope}, SignedHeaders={names}, Signature={signature}"
    )
    kind = http.client.HTTPSConnection if url.scheme == "https" else http.client.HTTPConnection
    connection = kind(url.netloc, timeout=10)
    try:
        connection.request("PUT", path, body=b"", headers=headers)
        answer = connection.getresponse()
        return answer.status, answer.read().decode(errors="replace")
    finally:
        connection.close()


for attempt in range(1, 61):
    try:
        status, body = put()
    except OSError as error:
        status, body = None, str(error)
    # 409: the bucket is there already, which is not an error.
    if status in (200, 409):
        print(f"bucket {bucket}: {status} after {attempt} attempt(s)")
        sys.exit(0)
    print(f"bucket {bucket}: attempt {attempt}: {status} {body[:200]}")
    time.sleep(1)
sys.exit(1)
PY
}

store_stop() { # the store's container goes, its log kept; its network and data go at the teardown
  if docker inspect "${store_name}" > /dev/null 2>&1; then
    { echo "== ${store_name} ${store_cell}"; docker logs "${store_name}" 2>&1; } >> "${report_dir}/store.log"
    docker rm -f "${store_name}" > /dev/null 2>&1 || acc_note "could not remove the store container ${store_name}"
  fi
  if (( store_tmpfs )) && mountpoint -q "${store_dir}" 2> /dev/null; then
    umount "${store_dir}" || acc_fail "the store's tmpfs at ${store_dir} would not unmount"
  fi
  store_pid=""
}

store_start() { # a fresh store for a cell
  store_stop
  rm -rf "${store_dir}" && mkdir -p "${store_dir}" || { acc_fail "cannot make the store's directory ${store_dir}"; return 1; }
  if (( store_tmpfs )); then
    mount -t tmpfs -o "size=${store_tmpfs_size},mode=0700" tmpfs "${store_dir}" \
      || { acc_fail "cannot mount a tmpfs at ${store_dir}"; return 1; }
  fi
  # A network of its own, not the default bridge: another run's Docker daemon starting with no
  # default bridge deletes docker0, which would take the store off the network mid-run.
  if ! docker network inspect "${store_net}" > /dev/null 2>&1; then
    docker network create "${store_net}" >> "${report_dir}/store.log" 2>&1 \
      || { acc_fail "cannot create the store's docker network ${store_net}"; return 1; }
  fi
  # Pinned to one NUMA node with a memory limit, so its page cache cannot hide its disk.
  docker run -d --name "${store_name}" --network "${store_net}" \
    --cpuset-cpus "$(op_store_cpus)" --cpuset-mems "${store_numa}" --memory "${store_memory}" \
    -p "127.0.0.1:${store_port}:9000" -v "${store_dir}:/data" --env-file "${secrets_dir}/store.env" \
    "${store_image}" server /data >> "${report_dir}/store.log" 2>&1 \
    || { acc_fail "the store did not start: $(op_tail "${report_dir}/store.log" 2)"; return 1; }
  store_pid=$(docker inspect -f '{{.State.Pid}}' "${store_name}" 2> /dev/null)
  [[ ${store_pid} =~ ^[1-9][0-9]*$ ]] || { acc_fail "the store's container has no process"; return 1; }
  op_bucket_create || { acc_fail "the store's bucket was not made in 60 s: $(op_tail "${report_dir}/bucket.log" 1)"; return 1; }
}

op_grow_descriptors() { # before any burst: a descriptor table grows by doubling, and each growth
  # waits for every CPU to pass a quiescent state, which no burst should pay for
  python3 -I - 127.0.0.1 "${store_port}" "${grow_connections}" <<'PY' >> "${report_dir}/store.log" 2>&1
import resource, socket, sys, time

host, port, count = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
want = min(hard, count + 64)
if soft < want:
    resource.setrlimit(resource.RLIMIT_NOFILE, (want, hard))
held = []
for _ in range(count):
    try:
        held.append(socket.create_connection((host, port), timeout=5))
    except OSError:
        break
time.sleep(1)
for connection in held:
    connection.close()
print(f"grew the store's descriptor tables: {len(held)} connections opened and closed")
PY
}

op_shape() { # <rtt ms> <loss %>: on the store's egress, which carries every response, so the delay
  # is the whole round trip and the loss falls on responses only; the queue holds what the delay
  # keeps in flight, so the delay caps no rate of its own
  nsenter -t "${store_pid}" -n tc qdisc replace dev eth0 root netem \
    delay "$1ms" loss "$2%" limit "$(acc_netem_limit "$1")" >> "${report_dir}/store.log" 2>&1
}

# ---- the quiet host ----------------------------------------------------------------------------
op_beside() { # a line for each thing running beside this run: other nodes, VMMs, guests
  local pid stat comm qemu=0
  acc_host_others
  while read -r pid stat comm; do
    # A zombie VMM can sit on a host for days; it is not running.
    [[ ${stat} == Z* ]] && continue
    case ${comm} in
      sandboxlet) echo "a reference node (pid ${pid})" ;;
      qemu-system-*|qemu-kvm) qemu=$((qemu + 1)) ;;
      # A content-addressed VMM's comm is the first 15 bytes of its long name.
      firecracker*|cloud-hyperviso*)
        acc_process_names_mount "${pid}" || echo "a ${comm} this run did not start (pid ${pid})" ;;
    esac
  done < <(ps -e -o pid=,stat=,comm= 2> /dev/null)
  (( qemu <= max_qemu )) || echo "${qemu} qemu guests (at most ${max_qemu})"
}

op_unquiet() { # why the host is not quiet now; nothing when it is
  local load
  read -r load _ < /proc/loadavg
  awk -v load="${load}" -v most="${max_load}" 'BEGIN { exit !(load < most) }' \
    || echo "a 1-minute load of ${load}, not under ${max_load}"
  op_beside
  if [[ -n ${perf_flag} && -e ${perf_flag} ]] && (( ! perf_flag_ours )); then
    echo "another run measures: ${perf_flag} holds $(head -c 120 "${perf_flag}" 2> /dev/null | tr '\n' ' ')"
  fi
}

op_quiet_gate() { # <tag>: two checks 30 s apart must both find the host quiet
  local deadline reasons
  (( quiet_gate )) || return 0
  deadline=$(( SECONDS + quiet_wait_secs ))
  while :; do
    reasons=$(op_unquiet)
    if [[ -z ${reasons} ]]; then
      sleep 30
      reasons=$(op_unquiet)
      if [[ -z ${reasons} ]]; then
        acc_note "$1: the host is quiet (two checks 30 s apart)"
        return 0
      fi
    fi
    if (( SECONDS >= deadline )); then
      quiet_reasons=$(printf '%s' "${reasons}" | head -n 4 | tr '\n' ';')
      return 1
    fi
    acc_note "$1: waiting for a quiet host: $(printf '%s' "${reasons}" | head -n 3 | tr '\n' ';')"
    sleep 30
  done
}

op_quiet_sampler_start() { # <tag>: every 2 s while the cell runs, what runs beside it
  local out="${report_dir}/quiet/$1.tsv"
  : > "${out}"
  (
    trap 'exit 0' TERM INT
    while :; do
      printf '%s\t%s\n' "$(acc_now_ms)" "$(op_beside | tr '\n' ';')" >> "${out}"
      sleep 2
    done
  ) &
  quiet_sampler_pid=$!
}

op_quiet_sampler_stop() { # <tag>: QUIET, NOT QUIET, or UNCHECKED on a host given --no-quiet-gate
  local beside
  if [[ -n ${quiet_sampler_pid} ]]; then
    kill -TERM "${quiet_sampler_pid}" 2> /dev/null
    wait "${quiet_sampler_pid}" 2> /dev/null
    quiet_sampler_pid=""
  fi
  [[ -n ${1:-} ]] || return 0
  beside=$(awk -F '\t' '$2 != "" { print $2 }' "${report_dir}/quiet/$1.tsv" 2> /dev/null | tr ';' '\n' \
    | sed '/^$/d' | sed 's/ (pid [0-9]*)//' | sort | uniq -c | sort -rn | head -n 5 | tr -s ' ' | tr '\n' ';')
  if [[ -n ${beside} ]]; then
    echo "NOT QUIET" > "${report_dir}/cells/$1.quiet"
    acc_note "NOT QUIET $1: it ran beside ${beside}"
  elif (( quiet_gate )); then
    echo "QUIET" > "${report_dir}/cells/$1.quiet"
  else
    echo "UNCHECKED" > "${report_dir}/cells/$1.quiet"
  fi
}

op_perf_flag_raise() { # <tag>: only once the host is quiet and the cell measures
  [[ -n ${perf_flag} ]] || return 0
  printf 'origin-populations pid %s cell %s since %s\n' "$$" "$1" "$(date -u +%FT%TZ)" > "${perf_flag}" \
    && perf_flag_ours=1
}

op_perf_flag_drop() { # within the cell's own time: holding it while waiting starves the others
  if (( perf_flag_ours )); then rm -f "${perf_flag}"; perf_flag_ours=0; fi
}

# ---- observation ------------------------------------------------------------------------------
op_cgroup_root() { # <node>: the node's cgroup tree, as its id and system directory name it
  local names node_id system_dir candidate dir
  names=$(acc_node_names "${report_dir}/$1.log" 2> /dev/null) || return 1
  IFS=$'\t' read -r node_id system_dir _ <<< "${names}"
  for candidate in "${system_dir}" "$(realpath -m "${system_dir}")"; do
    dir="${ACC_CGROUP_MOUNT:-/sys/fs/cgroup}/agentrun-${node_id}-$(printf '%s' "${candidate}" | sha256sum | cut -c1-8)"
    [[ -d ${dir} ]] && { echo "${dir}"; return 0; }
  done
  return 1
}

op_net_pid() { # <node>: the node's network process, as its metrics listener names it
  [[ -n ${net_metrics[$1]:-} ]] || return 0
  ss -ltnpH "sport = :${net_metrics[$1]##*:}" 2>/dev/null | grep -oE 'pid=[0-9]+' | head -n 1 | cut -d= -f2
}

op_observers_start() { # <tag>: the optional modes, from outside the node's processes
  local tag=$1 node pid tree name dir mtag
  local -a watched=(consumer) extra=()
  observer_tag=${tag}
  observer_traced=0
  observer_sampled=()
  (( host_memory )) && watched=("${nodes[@]}")
  if (( trace )); then
    pid=$(op_remote_pid consumer)
    # The node's VMMs by the cgroup tree they run in; the probes attach before the cell starts,
    # or its first faults go untimed.
    if ! tree=$(op_cgroup_root consumer); then
      acc_fail "${tag}: the consumer's cgroup tree was not found: the cell's latency is not traced"
    elif trace_start "${report_dir}/trace" "${tag}" "${tree}" "${pid:-0}" 2>> "${report_dir}/trace/${tag}.log"; then
      observer_traced=1
    else
      acc_fail "${tag}: the latency trace did not attach: $(op_tail "${report_dir}/trace/${tag}.log" 2)"
    fi
  fi
  if (( memory || host_memory )); then
    for node in "${watched[@]}"; do
      # The consumer's row is the cell's; another node's is the cell's with its name.
      mtag=${tag}
      [[ ${node} == consumer ]] || mtag="${tag}-${node}"
      if ! tree=$(op_cgroup_root "${node}"); then
        acc_fail "${tag}: the ${node}'s cgroup tree was not found: its memory is not sampled"
        continue
      fi
      extra=(metrics="http://${remote_metrics[${node}]}" node="$(op_control_pid "${node}")" net="$(op_net_pid "${node}")")
      name=0
      while read -r dir; do
        [[ -z ${dir} ]] || { extra+=("disk.${name}=${dir}"); name=$((name + 1)); }
      done < <(op_data_dirs "${node}"; hydration_list "${node}")
      pid=$(op_remote_pid "${node}")
      if memory_start "${report_dir}/memory" "${mtag}" "${tree}" "${pid:-0}" "${extra[@]}" \
          2>> "${report_dir}/memory/${mtag}.err"; then
        observer_sampled+=("${mtag}")
      else
        acc_fail "${tag}: the ${node}'s memory is not sampled: $(op_tail "${report_dir}/memory/${mtag}.err" 1)"
      fi
    done
  fi
}

op_observers_stop() { # ends what op_observers_start began and adds the cell's rows to trace.tsv and memory.tsv
  local mtag tag=${observer_tag:-}
  [[ -n ${tag} ]] || return 0
  if (( observer_traced )); then
    trace_stop "${report_dir}/trace" "${tag}" 2>> "${report_dir}/trace/${tag}.log"
    trace_table "${report_dir}/trace" "${tag}" "${report_dir}/trace.tsv" \
      || acc_fail "${tag}: the latency trace wrote no table"
    [[ ! -s ${report_dir}/trace/${tag}.notes ]] || acc_note "${tag}: $(tr '\n' ' ' < "${report_dir}/trace/${tag}.notes")"
  fi
  for mtag in "${observer_sampled[@]}"; do
    memory_stop "${report_dir}/memory" "${mtag}"
    memory_table "${report_dir}/memory" "${mtag}" "${report_dir}/memory.tsv" \
      || acc_fail "${mtag}: the memory summary was not written"
  done
  observer_tag=""
  observer_traced=0
  observer_sampled=()
}

# ---- the cell ---------------------------------------------------------------------------------
op_fill_memory() { # <guest MiB>: each guest writes min(half, 1024 MiB) of fresh random memory
  if [[ -n ${fill_memory_mib} ]]; then echo "${fill_memory_mib}"; else echo $(( $1 / 2 < 1024 ? $1 / 2 : 1024 )); fi
}

op_cell_label() { # <source> <realization> <memory> <guest MiB> <rtt> <loss>: every varying input,
  # in one string that is the report's cell, the key of populations.tsv, and the cell's name in
  # every table; two builds' tables line up only if their labels do
  local label entry node
  label="vmm=${vmm_backend} snapshot-mode=${snapshot_mode} cold-captures=${cold_captures} scratch-fs=${scratch_fs} "
  [[ -z ${origin_endpoint} ]] || label+="origin=external "
  (( ! peers )) || label+="peers=on "
  [[ -z ${hedge} ]] || label+="hedge=${hedge} "
  [[ -z ${readahead_stream} ]] || label+="readahead-stream=${readahead_stream} "
  [[ -z ${stream_max_window} ]] || label+="window=$(( stream_max_window / 1024 ))KiB "
  [[ -z ${background_budget} ]] || label+="background-budget=${background_budget} "
  [[ -z ${device_queues} ]] || label+="device-queues=${device_queues} "
  [[ -z ${maintenance_secs} ]] || label+="maintenance=${maintenance_secs}s "
  [[ -z ${memory_compression} ]] || label+="memory-compression=${memory_compression} "
  [[ -z ${jail_stock} ]] || label+="jail-stock=${jail_stock} "
  [[ -z ${process_pool} ]] || label+="process-pool=${process_pool} "
  [[ -z ${update_size} ]] || label+="update_size=${update_size} "
  [[ -z ${ublk_batch} ]] || label+="batch_io=${ublk_batch} "
  label+="rootfs=$1 realization=$2 memory=$3 guest=$4MiB "
  [[ -z ${vcpus} ]] || label+="vcpus=${vcpus} "
  [[ -z ${vcpus_max} ]] || label+="vcpus-max=${vcpus_max} "
  [[ -z ${mem_max_mib} ]] || label+="mem-max=${mem_max_mib}MiB "
  [[ -z ${mem_resize_mode} ]] || label+="mem-resize=${mem_resize_mode} "
  label+="rtt=$5ms loss=$6% playback=${playback} rootfs-playback=${rootfs_playback} install=${playback_install}"
  label+=" readahead=${readahead_pages:-${node_readahead_pages}}p cycles=${cycles} cycler=$( (( cycles > 1 )) && echo "${cycler_memory:-cell}" || echo none)"
  # Then a flag for every option away from its default.
  (( concurrency == 1 )) || label+=" concurrency=${concurrency}"
  (( checkpoints == concurrency )) || label+=" checkpoints=${checkpoints}"
  [[ ${predistribute} == none ]] || label+=" predistribute=${predistribute}"
  if [[ ${flat_disk} == on ]]; then label+=" flat-disk=on"; elif [[ ${predistribute} == full ]]; then label+=" flat-disk=off"; fi
  (( ! flat_memory )) || label+=" flat-memory=on"
  [[ -z ${hot_cap_mib} ]] || label+=" hot-cap=${hot_cap_mib}MiB"
  [[ -z ${hot_budget_gib} ]] || label+=" hot-budget=${hot_budget_gib}GiB"
  [[ -z ${hydration_max_gib} ]] || label+=" hydration-max=${hydration_max_gib}GiB"
  [[ -z ${max_concurrent_restores} ]] || label+=" max-restores=${max_concurrent_restores}"
  [[ ${producer_start} == boot ]] || label+=" producer-start=${producer_start}"
  [[ -z ${fill_memory_mib} ]] || label+=" fill-memory=${fill_memory_mib}MiB"
  (( fill_disk_mib == 16 )) || label+=" fill-disk=${fill_disk_mib}MiB"
  (( prefetch_pages == 0 )) || label+=" prefetch-pages=${prefetch_pages}"
  (( ! placed_creates )) || label+=" placed=${placed_base}"
  [[ -z ${placed_template} ]] || label+=" placed-template=${placed_template}"
  [[ -z ${registered_template} ]] || label+=" registered-template=${registered_template}"
  (( ! producer_probe_template )) || label+=" producer-probe-template=on"
  (( ! producer_holds_whole )) || label+=" producer-holds-whole=on"
  (( ! producer_builds_unfilled )) || label+=" producer-builds-unfilled=on"
  [[ -z ${template_start} ]] || label+=" template-start=on"
  [[ -z ${aio_dir} ]] || label+=" aio=${aio_template}"
  (( ! skip_burst_read_back )) || label+=" skip-burst-read-back=on"
  (( ! connect_in_burst )) || label+=" connect-in-burst=on"
  [[ -z ${before_burst} ]] || label+=" before-burst=on"
  (( ! drop_caches )) || label+=" drop-caches=on"
  (( ! disk_reread )) || label+=" disk-reread=on"
  [[ -z ${probe_tail_secs} ]] || label+=" probe-tail=${probe_tail_secs}s"
  [[ -z ${samples} ]] || label+=" samples=${samples}"
  [[ -z ${warmup} ]] || label+=" warmup=${warmup}"
  [[ -z ${make_concurrency} ]] || label+=" make-concurrency=${make_concurrency}"
  [[ -z ${late_settle_secs} ]] || label+=" late-settle=${late_settle_secs}s"
  (( ! resize_after_restore )) || label+=" resize-after-restore=on"
  (( ! warm_restore )) || label+=" warm-restore=on"
  [[ -z ${warm_burst} ]] || label+=" warm-burst=${warm_burst}"
  (( ! warm_outage )) || label+=" warm-outage=on"
  (( ! remote_kill )) || label+=" remote-kill=${remote_signal}"
  [[ -z ${remote_cpus} ]] || label+=" remote-cpus=$(cpu_count "${remote_cpus}")"
  [[ -z ${remote_malloc_conf} ]] || label+=" remote-malloc-conf=${remote_malloc_conf}"
  (( ! aio_producer_configured )) || label+=" aio-producer-configured=on"
  (( ! control_kill )) || label+=" control-kill=on"
  (( ! restart_fresh )) || label+=" restart-fresh=on"
  [[ -z ${restarts} ]] || label+=" restarts=${restarts}"
  (( ! verify_disk_outage )) || label+=" verify-disk-outage=on"
  (( ! verify_flat_outage )) || label+=" verify-flat-outage=on"
  (( ! verify_missing_outage )) || label+=" verify-missing-outage=on"
  (( ! outage_creates )) || label+=" outage-creates=on"
  [[ -z ${local_template} ]] || label+=" local-template=${local_template}"
  [[ -z ${publish_beside_mib} ]] || label+=" publish-beside=${publish_beside_mib}MiB"
  [[ -z ${capture_mode} ]] || label+=" capture-mode=${capture_mode}"
  (( ! verify_empty_base )) || label+=" verify-empty-base=on"
  (( ! verify_recapture )) || label+=" verify-recapture=on"
  [[ -z ${fetch_config} ]] || label+=" fetch-config=$(basename "${fetch_config}")"
  [[ -z ${source_profile} ]] || label+=" source-profile=${source_profile}"
  [[ -z ${prefault_threads} ]] || label+=" prefault-threads=${prefault_threads}"
  [[ -z ${prefault_threads_node} ]] || label+=" prefault-threads-node=${prefault_threads_node}"
  [[ -z ${ublk_copy} ]] || label+=" ublk-copy=${ublk_copy}"
  (( ! store_tmpfs )) || label+=" store=tmpfs"
  for node in "${nodes[@]}"; do
    [[ -z ${node_dir_of[${node}]:-} ]] || label+=" node-dir:${node}=on"
    [[ -z ${node_disks_of[${node}]:-} ]] || label+=" node-disks:${node}=$(op_disk_dirs "${node}" | wc -l)"
    [[ -z ${node_cpus_of[${node}]:-} ]] || label+=" node-cpus:${node}=$(cpu_count "${node_cpus_of[${node}]}")"
    [[ -z ${node_memory_gib_of[${node}]:-} ]] || label+=" node-memory:${node}=${node_memory_gib_of[${node}]}GiB"
  done
  for entry in "${remote_settings[@]}"; do label+=" remote:${entry}"; done
  for entry in "${remote_memory_settings[@]}"; do label+=" remote-memory:${entry}"; done
  for entry in "${pool_settings[@]}"; do label+=" pool:${entry}"; done
  for entry in "${node_settings[@]}"; do label+=" setting:${entry}"; done
  (( ! trace )) || label+=" trace=on"
  (( ! memory )) || label+=" memory=on"
  (( ! host_memory )) || label+=" host-memory=on"
  printf '%s' "${label}"
}

op_outage_scripts() { # the commands the bench ends and starts the consumer's processes with
  local run="${mount_dir}/consumer/run" file="${config_dir}/consumer.toml" port
  port=$(op_api_port consumer)
  # The pair the bench restarts the consumer's remote process with, timed to the millisecond: the
  # stop returns once the process's record lock on remote.lock is free, polled every millisecond,
  # and the start polls the new process's serving answer every 10 ms (for up to 300 s), failing at
  # once if the process died. The stop finds the process by the lock it holds and sends it
  # ${remote_signal}.
  local restart_cpus=${remote_cpus:-${node_cpus_of[consumer]:-}}
  cat > "${config_dir}/consumer-remote-kill.sh" <<EOF
#!/usr/bin/env bash
pids=\$(fuser '${run}/remote.lock' 2> /dev/null | tr -s ' ' '\n' | grep -E '^[0-9]+\$')
[[ -n \${pids} ]] || exit 1
# shellcheck disable=SC2086
kill -${remote_signal} \${pids} || exit 1
# Gone once its lock is free, which is what its replacement takes. Not once its leader is a zombie:
# the leader exits before the other threads, and the lock goes only as the last of them closes the
# process's descriptor table, so a replacement started earlier finds the lock held and exits. A
# record lock: flock(1) does not see it.
exec python3 -I -c '
import fcntl, sys, time
deadline = time.monotonic() + 120
with open(sys.argv[1], "r+") as lock:
    while True:
        try:
            fcntl.lockf(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            if time.monotonic() > deadline:
                sys.exit(1)
            time.sleep(0.001)
            continue
        fcntl.lockf(lock, fcntl.LOCK_UN)
        sys.exit(0)
' '${run}/remote.lock'
EOF
  cat > "${config_dir}/consumer-remote-start.sh" <<EOF
#!/usr/bin/env bash
# Starts the consumer's remote process again and waits until it serves.
cd '${repo}' || exit 1
setsid nohup ${restart_cpus:+taskset -c '${restart_cpus}'} env RUST_LOG='${ACC_REMOTE_LOG:-agentrun=info,warn}' \\
  ${remote_malloc_conf:+MALLOC_CONF='${remote_malloc_conf}'} '${bin}/agentrund' remote --config '${file}' \\
  >> '${report_dir}/consumer-remote.log' 2>&1 < /dev/null &
pid=\$!
for (( i = 0; i < 30000; i++ )); do
  '${bin}/agentrund' remote-ask --socket '${run}/remote.sock' serving > /dev/null 2>&1 && exit 0
  kill -0 "\${pid}" 2> /dev/null || exit 1
  sleep 0.01
done
exit 1
EOF
  cat > "${config_dir}/consumer-control-kill.sh" <<EOF
#!/bin/sh
# Ends the consumer's control process as a crash would: the process that listens on its port.
pid=\$(ss -ltnpH 'sport = :${port}' | grep -oE 'pid=[0-9]+' | head -n 1 | cut -d= -f2)
[ -n "\$pid" ] && exec kill -KILL "\$pid"
exit 1
EOF
  cat > "${config_dir}/consumer-control-start.sh" <<EOF
#!/bin/sh
# Starts the consumer's control process again and waits until it is ready.
cd '${repo}' || exit 1
setsid nohup env RUST_LOG='agentrun=info,warn,perf=debug' '${bin}/agentrund' --config '${file}' \
  >> '${report_dir}/consumer.log' 2>&1 < /dev/null &
i=0
while [ "\$i" -lt 240 ]; do
  [ "\$(curl -s -o /dev/null -w '%{http_code}' 'http://127.0.0.1:${port}/readyz')" = 200 ] && exit 0
  i=\$((i + 1)); sleep 1
done
exit 1
EOF
  chmod 0755 "${config_dir}"/consumer-{remote,control}-{kill,start}.sh
}

op_remote_pid_script() { # the command the bench reads the consumer's remote process's ID with:
  # the process that holds the record lock of its run directory, else the one that listens on its
  # metrics port; its peak memory and threads around each burst are read from /proc by that ID
  local run="${mount_dir}/consumer/run"
  cat > "${config_dir}/consumer-remote-pid.sh" <<EOF
#!/usr/bin/env bash
pid=\$(fuser '${run}/remote.lock' 2> /dev/null | tr -s ' ' '\n' | grep -E '^[0-9]+\$' | head -n 1)
if [[ -z \${pid} ]]; then
  pid=\$(ss -ltnpH 'sport = :${remote_metrics[consumer]##*:}' 2> /dev/null | grep -oE 'pid=[0-9]+' | head -n 1 | cut -d= -f2)
fi
[[ -n \${pid} ]] || exit 1
echo "\${pid}"
EOF
  chmod 0755 "${config_dir}/consumer-remote-pid.sh"
}

op_before_burst_file() { # the command each burst runs first: --before-burst's, then with
  # --drop-caches-before-burst every relevant filesystem written back and the page cache dropped,
  # so each burst meets its templates cold
  local file="${config_dir}/before-burst.sh" path node disk
  {
    echo '#!/bin/sh'
    echo 'set -e'
    [[ -z ${before_burst} ]] || printf '%s\n' "${before_burst}"
    if (( drop_caches )); then
      for path in "${mount_dir}" "${store_dir}"; do printf "sync -f '%s'\n" "${path}"; done
      for node in "${nodes[@]}"; do
        [[ -z ${node_dir_of[${node}]:-} ]] || printf "sync -f '%s'\n" "${mount_dir}/${node}"
        while read -r disk; do [[ -z ${disk} ]] || printf "sync -f '%s'\n" "${disk}"; done < <(op_disk_dirs "${node}")
      done
      echo 'echo 3 > /proc/sys/vm/drop_caches'
    fi
  } > "${file}"
  chmod 0755 "${file}"
  echo "${file}"
}

op_bench_args() { # <label> <tag> <realization> <memory> <guest MiB>: fills bench_args
  local label=$1 tag=$2 realization=$3 memory_backend=$4 mem=$5 id
  bench_args=(
    --producer "http://127.0.0.1:$(op_api_port producer)"
    --producer-instance "${incarnation[producer]}"
    --producer-start "${producer_start}"
    --producer-token-file "${secrets_dir}/producer/tenant-token"
    --producer-control-token-file "${secrets_dir}/producer/control-token"
    --consumer "http://127.0.0.1:$(op_api_port consumer)"
    --consumer-instance "${incarnation[consumer]}"
    --consumer-token-file "${secrets_dir}/consumer/tenant-token"
    --consumer-control-token-file "${secrets_dir}/consumer/control-token"
    --consumer-remote-metrics "http://${remote_metrics[consumer]}"
    --consumer-node-id "${node_id[consumer]}"
    --placement-domain "${placement_domain}"
    --template acceptance
    --vmm-backend "$([[ ${vmm_backend} == cloud-hv ]] && echo cloud-hypervisor || echo "${vmm_backend}")"
    --mem-mib "${mem}"
    --fill-memory-mib "$(op_fill_memory "${mem}")"
    --fill-disk-mib "${fill_disk_mib}"
    --rootfs "${realization}"
    --remote-pid-command "${config_dir}/consumer-remote-pid.sh"
    --concurrency "${concurrency}"
    --checkpoints "${checkpoints}"
    --cell "${label}"
    --output "${report_dir}/cells/${tag}.json"
    --predistribute "${predistribute}"
    --origin-id "${origin_id}"
    --push-fence "${push_fence}"
  )
  # The memory backends the matrix runs map memory from the device; the bench names that by a switch.
  [[ ${memory_backend} != device ]] || bench_args+=(--remote-memory)
  [[ -z ${vcpus} ]] || bench_args+=(--vcpus "${vcpus}")
  [[ -z ${vcpus_max} ]] || bench_args+=(--vcpus-max "${vcpus_max}")
  [[ -z ${mem_max_mib} ]] || bench_args+=(--mem-max-mib "${mem_max_mib}")
  [[ -z ${mem_resize_mode} ]] || bench_args+=(--mem-resize-mode "${mem_resize_mode}")
  [[ -z ${fill_wait_secs} ]] || bench_args+=(--fill-wait-secs "${fill_wait_secs}")
  [[ -z ${make_concurrency} ]] || bench_args+=(--make-concurrency "${make_concurrency}")
  [[ -z ${warmup} ]] || bench_args+=(--warmup "${warmup}")
  [[ -z ${samples} ]] || bench_args+=(--samples "${samples}")
  [[ -z ${predistribute_wait_secs} ]] || bench_args+=(--predistribute-wait-secs "${predistribute_wait_secs}")
  [[ ${flat_disk} != on ]] || bench_args+=(--flat-disk)
  (( ! flat_memory )) || bench_args+=(--flat-memory)
  [[ -z ${late_settle_secs} ]] || bench_args+=(--late-settle-secs "${late_settle_secs}")
  (( ! skip_burst_read_back )) || bench_args+=(--skip-burst-read-back)
  (( ! connect_in_burst )) || bench_args+=(--connect-in-burst)
  [[ -z ${before_burst}$( (( drop_caches )) && echo on) ]] || bench_args+=(--before-burst "$(op_before_burst_file)")
  (( ! disk_reread )) || bench_args+=(--disk-reread)
  [[ -z ${probe_tail_secs} ]] || bench_args+=(--probe-tail-secs "${probe_tail_secs}")
  # The registered templates (and the producer's probe of them) are refused up front as not yet
  # ported, and so not passed: the bench would refuse the whole cell for them.
  if (( placed_creates )); then
    bench_args+=(
      --placed-creates "${placed_count:-${concurrency}}"
      --placed-base "${placed_base}"
      --consumer-placement "127.0.0.1:$((port_base + 6))"
    )
    [[ -z ${placed_template} ]] || bench_args+=(--placed-template "${placed_template}")
    [[ -z ${template_start} ]] || bench_args+=(--template-start "${template_start}")
  fi
  (( ! producer_holds_whole )) || bench_args+=(--producer-holds-whole)
  (( ! producer_builds_unfilled )) || bench_args+=(--producer-builds-unfilled)
  if [[ -n ${aio_dir} ]]; then
    id=$(jq -r --arg name "${aio_template}" '.templates[] | select(.name == $name) | .id' "${aio_dir}/templates.json")
    bench_args+=(
      --aio-usable
      --placed-template "${aio_template}"
      --business-id "${id}"
      --gateway-port "$(acc_json "${aio_dir}/templates.json" gateway_port)"
      --business-port "$(acc_json "${aio_dir}/templates.json" business_port)"
      --consumer-ingress "127.0.0.1:$(op_ingress_port consumer)"
      --consumer-ticket-seed-file "$(op_toml_get "${config_dir}/consumer.toml" auth ticket_seed_file)"
      --consumer-ticket-kid "$(op_toml_get "${config_dir}/consumer.toml" auth ticket_kid)"
    )
    [[ -z ${usable_timeout_secs} ]] || bench_args+=(--usable-timeout-secs "${usable_timeout_secs}")
  fi
  if (( cycles > 1 )); then
    bench_args+=(
      --cycles "${cycles}"
      --cycler "http://127.0.0.1:$(op_api_port cycler)"
      --cycler-instance "${incarnation[cycler]}"
      --cycler-control-token-file "${secrets_dir}/cycler/control-token"
      --cycler-token-file "${secrets_dir}/cycler/tenant-token"
    )
  fi
  (( ! resize_after_restore )) || bench_args+=(--resize-after-restore)
  (( ! warm_restore )) || bench_args+=(--warm-restore)
  (( ! host_memory )) || bench_args+=(--host-memory)
  [[ -z ${remote_cpu_command} ]] || bench_args+=(--remote-cpu-command "${remote_cpu_command}")
  if (( remote_kill )); then
    bench_args+=(--remote-kill "${config_dir}/consumer-remote-kill.sh" --remote-start "${config_dir}/consumer-remote-start.sh")
  fi
  if (( control_kill || verify_control_outage )); then
    bench_args+=(--control-kill "${config_dir}/consumer-control-kill.sh" --control-start "${config_dir}/consumer-control-start.sh")
  fi
  (( ! verify_control_outage )) || bench_args+=(--verify-control-outage)
  (( ! restart_fresh )) || bench_args+=(--restart-fresh)
  [[ -z ${restarts} ]] || bench_args+=(--restarts "${restarts}")
  # A warm burst takes from stock the consumer builds of each burst's pushed checkpoints: N stocked
  # guests where given, else one for each take. The outage inspections and the cold captures are
  # refused up front as not yet ported, and so not passed: the bench would refuse every cell.
  if [[ -n ${warm_burst} ]] || (( warm_outage )); then
    bench_args+=(--warm-burst)
    [[ -z ${warm_burst} || ${warm_burst} == on ]] || bench_args+=(--warm-stock "${warm_burst}")
    (( ! warm_outage )) || bench_args+=(--warm-outage)
  fi
  (( ! outage_creates )) || bench_args+=(--outage-creates "${outage_creates}")
  [[ -z ${local_template} ]] || bench_args+=(--local-template "${local_template}")
  [[ -z ${publish_beside_mib} ]] || bench_args+=(--publish-beside-mib "${publish_beside_mib}")
  (( ! verify_recapture )) || bench_args+=(--verify-recapture)
  [[ -z ${fetch_config} ]] || bench_args+=(--fetch-config "${fetch_config}")
  [[ -z ${source_profile} ]] || bench_args+=(--source-profile "${source_profile}")
  (( ! peers )) || bench_args+=(--peer-endpoint "127.0.0.1:$(op_range_port producer)")
}

op_headline() { # <report>: the cell's figures straight out of its report
  jq -r '
    def ms: if . == null then "-" else ((. / 100 | round) / 10 | tostring) end;
    def rank($q): sort | if length == 0 then null else .[([([(($q * length) | ceil), 1] | max), length] | min) - 1] end;
    [ (.bursts // []) as $bursts
      | "\(.samples // ($bursts | length)) burst(s): wall p50 \(.restore_us.p50 | ms) ms, p99 \(.restore_us.p99 | ms) ms; each restore p50 \(.burst_restore_us.p50 | ms) p99 \(.burst_restore_us.p99 | ms); failed \([$bursts[].failed] | add // 0)",
      (select((.usable_us.count // 0) > 0) | "each usable p50 \(.usable_us.p50 | ms) p99 \(.usable_us.p99 | ms)"),
      (select(.warm_restore_us != null) | "warm restore \(.warm_restore_us | ms) ms"),
      ([$bursts[] | .warm | select(. != null)] as $warm | select($warm | length > 0)
        | "warm takes \([$warm[].taken] | add) of \([$warm[].built] | add) stocked, \([$warm[].no_warm] | add) found none, \([$warm[].digest_mismatches | length] | add) fill(s) mismatched"),
      (select((.placed_usable_us.count // 0) > 0) | "placed usable p50 \(.placed_usable_us.p50 | ms) p99 \(.placed_usable_us.p99 | ms), the last after \(.placed_usable_us.max | ms) ms"),
      (select(.control_outage != null) | "control outage down \(.control_outage.down_ms | round) ms, \(.control_outage.failures | length) failure(s)")
    ] | join("; ")' "$1" 2> /dev/null
}

op_failed_records() { # <tag>: a backing that failed wrote its reason in its records, and that
  # reason is the only one a failed cell has; copy them before the scratch they are on goes
  local tag=$1 node kind dir
  for node in "${nodes[@]}"; do
    for dir in "${mount_dir}/${node}" $(op_data_dirs "${node}"); do
      for kind in memory-backings root-backings publications; do
        [[ -d ${dir}/${kind} ]] || continue
        mkdir -p "${report_dir}/failed/${tag}/${node}/${dir#"${mount_dir}/"}"
        cp -a "${dir}/${kind}" "${report_dir}/failed/${tag}/${node}/${dir#"${mount_dir}/"}/" 2> /dev/null
      done
    done
  done
}

op_held() { # <tag> <node>: every object the node held when the cell ended, by digest and size:
  # whether a peer could have served a read is whether it held the object, and only this shows it
  local tag=$1 node=$2 out="${report_dir}/held/$1-$2.tsv" records="${report_dir}/held/$1-$2-records"
  local -a dirs=("${mount_dir}/${node}")
  mapfile -t -O 1 dirs < <(op_disk_dirs "${node}")
  python3 -I - "${mount_dir}" "${dirs[@]}" > "${out}" <<'PY'
import os, re, sys

DIGEST = re.compile(r"(?<![0-9a-f])([0-9a-f]{64})(?![0-9a-f])")
mount, roots = sys.argv[1], sys.argv[2:]
print("digest\tbytes\tpath")
rows = []
for root in roots:
    for top, dirnames, files in os.walk(root):
        dirnames[:] = [name for name in dirnames if name not in ("run", "vms")]
        for name in files:
            found = DIGEST.search(name)
            if not found:
                continue
            path = os.path.join(top, name)
            try:
                st = os.lstat(path)
            except OSError:
                continue
            if not os.path.isfile(path) or os.path.islink(path):
                continue
            rows.append((found.group(1), st.st_size, os.path.relpath(path, mount)))
for digest, size, path in sorted(rows):
    print(f"{digest}\t{size}\t{path}")
PY
  mkdir -p "${records}"
  (cd "${mount_dir}/${node}" && find . -name 'remote.*.json' -type f -exec cp --parents -t "${records}" {} + 2> /dev/null)
}

op_ublk_list() { # every ublk device on the host: its number, when its node was made, who holds it
  local dev made holders
  printf 'device\tmade_s\tholders\n'
  for dev in /dev/ublkc*; do
    [[ -e ${dev} ]] || continue
    made=$(stat -c %Z "${dev}" 2> /dev/null || echo 0)
    holders=$(fuser "${dev}" 2> /dev/null | tr -s ' ' '\n' | grep -E '^[0-9]+$' | tr '\n' ',' | sed 's/,$//')
    printf '%s\t%s\t%s\n' "${dev#/dev/ublkc}" "${made}" "${holders:--}"
  done
}

op_ublk_leaks() { # after the remote processes stopped: the devices this run left. A device made
  # before either remote process started, or one a live process still holds, is another tenant's:
  # check the timestamps before believing a leak
  local after="${report_dir}/ublk/after.tsv" leaks
  [[ -n ${first_remote_start_s} ]] || return 0
  op_ublk_list > "${after}"
  leaks=$(awk -F '\t' -v since="${first_remote_start_s}" '
    NR == FNR { if (FNR > 1) before[$1 "\t" $2] = 1; next }
    FNR > 1 && !(($1 "\t" $2) in before) {
      if ($2 >= since && $3 == "-") print $1
      else printf "not this run'"'"'s: ublk %s made at %s held by %s\n", $1, $2, $3 > "/dev/stderr"
    }' "${report_dir}/ublk/before.tsv" "${after}" 2>> "${report_dir}/ublk/not-ours.log" | tr '\n' ' ')
  if [[ -n ${leaks} ]]; then
    acc_fail "the host keeps ublk devices this run made, unheld: ${leaks}(ublk/after.tsv)"
  else
    acc_note "the host's ublk devices are back to their baseline, but for others' ($(wc -l < "${report_dir}/ublk/not-ours.log" 2> /dev/null || echo 0) not this run's)"
  fi
}

op_scrape() { # <tag> <before|after>: the remote processes' counters and the consumer's control process
  local tag=$1 when=$2 node
  for node in consumer producer; do
    curl -sS --max-time 10 -o "${report_dir}/metrics/${tag}.${node}.${when}.prom" \
      "http://${remote_metrics[${node}]}/metrics" 2>> "${report_dir}/scrape.log" \
      || acc_note "${tag}: the ${node}'s remote process did not answer its ${when} scrape"
  done
  curl -sS --max-time 10 -H "Authorization: Bearer $(cat "${secrets_dir}/consumer/control-token")" \
    -o "${report_dir}/metrics/${tag}.consumer-control.${when}.prom" \
    "http://127.0.0.1:$(op_api_port consumer)/metrics" 2>> "${report_dir}/scrape.log" \
    || acc_note "${tag}: the consumer's control process did not answer its ${when} scrape"
}

run_cell() { # <source> <realization> <memory backend> <guest MiB> <rtt> <loss>
  local source=$1 realization=$2 memory_backend=$3 mem=$4 rtt=$5 loss=$6 label tag output status headline line
  label=$(op_cell_label "$@")
  tag="${source}-${realization}-${memory_backend}-${mem}-${rtt}ms-${loss}"
  output="${report_dir}/cells/${tag}.json"
  cells_run=$((cells_run + 1))
  acc_note "== ${label}"
  store_cell=${tag}

  # The quiet host, before anything of the cell runs.
  quiet_reasons=""
  if ! op_quiet_gate "${tag}"; then
    acc_fail "${tag}: the host was not quiet within ${quiet_wait_secs} s (${quiet_reasons}); the cell was not run"
    echo "NOT QUIET" > "${report_dir}/cells/${tag}.quiet"
    return 1
  fi
  for line in "${nodes[@]}"; do
    acc_remote_serving "${mount_dir}/${line}/run" > /dev/null 2>&1 \
      || { acc_fail "${tag}: the ${line}'s remote process does not serve; the cell was not run"; return 1; }
  done

  # A fresh store, its descriptor tables grown, its link shaped.
  if [[ -z ${origin_endpoint} ]]; then
    store_start || { acc_fail "${tag}: no store; the cell was not run"; return 1; }
    op_grow_descriptors
  fi
  if [[ -z ${origin_endpoint} ]]; then
    op_shape "${rtt}" "${loss}" || { acc_fail "${tag}: the store's link was not shaped: $(op_tail "${report_dir}/store.log" 1)"; return 1; }
  fi
  op_ublk_list > "${report_dir}/ublk/${tag}.before.tsv"
  op_scrape "${tag}" before
  # A new bench process resets its revisions, so each cell needs a fresh fence: the first is one
  # past --push-fence.
  push_fence=$((push_fence + 1))
  op_bench_args "${label}" "${tag}" "${realization}" "${memory_backend}" "${mem}"

  op_perf_flag_raise "${tag}"
  op_quiet_sampler_start "${tag}"
  op_observers_start "${tag}"
  printf '\n== %s\n== %s\n' "${label}" "${bench} ${bench_args[*]}" >> "${report_dir}/bench.log"
  "${bench}" "${bench_args[@]}" >> "${report_dir}/bench.log" 2>&1
  status=$?
  op_observers_stop
  op_quiet_sampler_stop "${tag}"
  op_perf_flag_drop

  if (( status == 0 )) && [[ -s ${output} ]]; then
    headline=$(op_headline "${output}")
    acc_pass "${tag}: ${headline:-the report holds no restore figures}"
  else
    line=$(tail -n 20 "${report_dir}/bench.log" | grep -o 'not yet ported: .*' | tail -n 1)
    if [[ -n ${line} ]]; then
      line=${line#not yet ported: }
      acc_unported "${tag}: ${line%%: *}" "${line#*: }"
    else
      acc_fail "${tag}: the bench exited ${status}: $(op_tail "${report_dir}/bench.log" 2)"
    fi
    op_failed_records "${tag}"
  fi

  # The remote process publishes its counters every five seconds: a short burst can fall between
  # two publications, but the whole cell's change, read after one more, does not.
  sleep 12
  op_scrape "${tag}" after
  op_ublk_list > "${report_dir}/ublk/${tag}.after.tsv"
  op_held "${tag}" producer
  op_held "${tag}" consumer
  (( status == 0 ))
}

# ---- the tables -------------------------------------------------------------------------------
write_tables() {
  tables_written=1
  # Each column from the summary the bench's report writes: a reported burst (warmups are not
  # reported) is a sample (samples); restore_us is the bursts' walls, each its slowest restore;
  # burst_restore_us is every restore of every reported burst; usable_us every restore's time to its
  # guest's first answer; read_back_us every read-back; the warm restore is one sample
  # (warm_restore_us); the placed usable figures are the placed creates' (placed_usable_us); a
  # restart column is the median span its process was down (restarts[].down_ms). Percentiles are
  # nearest-rank, as the report's own.
  python3 -I - "${report_dir}/cells" > "${report_dir}/populations.tsv" <<'PY'
import json, math, os, sys

cells = sys.argv[1]


def rank(values, q):
    values = sorted(v for v in values if isinstance(v, (int, float)))
    if not values:
        return None
    return values[min(len(values), max(1, math.ceil(q * len(values)))) - 1]


def figure(value):
    if value is None:
        return "-"
    if isinstance(value, float):
        return f"{value:.0f}"
    return str(value)


def down_ms(values):
    # A process's restarts: the median of the spans it was down, in ms to a tenth.
    middle = rank(values or [], 0.50)
    return "-" if middle is None else f"{middle:.1f}"


def summary(doc, key, field):
    value = doc.get(key)
    return value.get(field) if isinstance(value, dict) and value.get("count") else None


columns = [
    "cell", "samples", "restore_us_p50", "restore_us_p99", "burst_restore_us_p50", "burst_restore_us_p99",
    "usable_us_p50", "usable_us_p99", "read_back_us_p50", "read_back_us_p99",
    "warm_restore_us_p50", "warm_restore_us_p99", "placed_usable_us_p50", "placed_usable_us_p99",
    "usable_last_us", "remote_restart_ms", "control_restart_ms", "quiet", "tag",
]
print("\t".join(columns))
for name in sorted(os.listdir(cells)):
    if not name.endswith(".json"):
        continue
    tag = name[: -len(".json")]
    try:
        with open(os.path.join(cells, name), encoding="utf-8") as handle:
            doc = json.load(handle)
    except (OSError, ValueError):
        continue
    bursts = [burst for burst in doc.get("bursts") or [] if isinstance(burst, dict)]
    warm = doc.get("warm_restore_us")
    down = {}
    for restart in doc.get("restarts") or []:
        if isinstance(restart, dict) and isinstance(restart.get("down_ms"), (int, float)):
            down.setdefault(restart.get("process"), []).append(restart["down_ms"])
    quiet = "-"
    try:
        with open(os.path.join(cells, tag + ".quiet"), encoding="utf-8") as handle:
            quiet = handle.read().strip() or "-"
    except OSError:
        pass
    row = [
        str(doc.get("cell") or tag).replace("\t", " "),
        figure(doc.get("samples", len(bursts))),
        figure(summary(doc, "restore_us", "p50")),
        figure(summary(doc, "restore_us", "p99")),
        figure(summary(doc, "burst_restore_us", "p50")),
        figure(summary(doc, "burst_restore_us", "p99")),
        figure(summary(doc, "usable_us", "p50")),
        figure(summary(doc, "usable_us", "p99")),
        figure(summary(doc, "read_back_us", "p50")),
        figure(summary(doc, "read_back_us", "p99")),
        figure(warm),
        figure(warm),
        figure(summary(doc, "placed_usable_us", "p50")),
        figure(summary(doc, "placed_usable_us", "p99")),
        figure(summary(doc, "placed_usable_us", "max")),
        down_ms(down.get("remote")),
        down_ms(down.get("control")),
        quiet,
        tag,
    ]
    print("\t".join(row))
PY
  python3 -I scripts/fetch-counters.py "${report_dir}/metrics" > "${report_dir}/fetch.tsv" 2>> "${report_dir}/scrape.log" \
    || acc_note "fetch-counters.py could not reduce ${report_dir}/metrics"
}

# ---- the teardown: the order is the specification ---------------------------------------------
teardown() {
  local node unported
  trap - EXIT
  op_observers_stop
  op_quiet_sampler_stop ""
  op_perf_flag_drop
  (( tables_written )) || write_tables
  # Warn when the host was not this run's.
  acc_alone "at end" || acc_note "WARN the host was not this run's alone at end"
  # The control processes, then the guests, then each node's backings, remote and network process.
  op_nodes_stop
  op_ublk_leaks
  [[ -d ${config_dir} ]] && cp -r "${config_dir}" "${report_dir}/" 2> /dev/null
  if [[ -n ${origin_endpoint} ]]; then
    # Everything this run wrote under its own prefix, and nothing else.
    python3 -I scripts/external-origin-clean.py "${store_endpoint}" "${store_region}" "${store_bucket}" \
      "${store_prefix}" "${store_addressing}" "${origin_prefix_base}" >> "${report_dir}/origin-clean.log" 2>&1 \
      || acc_fail "the external origin may still hold objects under ${store_prefix} (origin-clean.log)"
  else
    store_stop
  fi
  docker network rm "${store_net}" > /dev/null 2>&1
  [[ -z ${store_dir} ]] || rm -rf "${store_dir}"
  # Egress workers outlive their control process by design: only the units this run's records name.
  acc_stop_egress_workers
  acc_scratch_destroy "${vmm_binary}"
  for node in "${nodes[@]}"; do acc_cgroup_tree_destroy "${report_dir}/${node}.log"; done
  for node in "${nodes[@]}"; do acc_native_net_destroy "${report_dir}/${node}.log" "${report_dir}/config/${node}.toml"; done

  if (( ACC_FAILURES > 0 )); then
    unported=$(acc_unported_list)
    [[ -z ${unported} ]] || acc_note "RESULT not yet ported: ${unported}"
    acc_note "RESULT ${ACC_FAILURES} cell(s) or step(s) failed; report in ${report_dir}"
    exit 1
  fi
  acc_note "RESULT every cell measured; table in ${report_dir}/populations.tsv"
  exit 0
}

# ================================================================================================
# The run.
# ================================================================================================

# ---- sanity and the report ---------------------------------------------------------------------
acc_report_init "${report_dir}"
mkdir -p "${report_dir}/cells" "${report_dir}/metrics" "${report_dir}/held" "${report_dir}/failed" \
  "${report_dir}/quiet" "${report_dir}/ublk"
(( ! trace )) || mkdir -p "${report_dir}/trace"
(( ! memory && ! host_memory )) || mkdir -p "${report_dir}/memory"
acc_note "origin-populations: ${nodes[*]} on ${#nodes[@]} claimed planes (slot ${ACC_SLOT:-0}); ports ${port_base}-$((port_base + 9)); report in ${report_dir}"

host_tools=(curl jq python3 fuser ss mount umount mountpoint findmnt docker nsenter tc e2fsck resize2fs truncate od stat)
(( ! trace )) || host_tools+=(bpftrace)
acc_require_host "${host_tools[@]}"
# The observers are libraries: each starts and stops beside the cell and adds its rows to a table.
if (( trace )); then
  # shellcheck source=scripts/trace-latency.sh
  source scripts/trace-latency.sh || acc_die "scripts/trace-latency.sh does not source"
  trace_require 2> "${report_dir}/trace/require.log" || acc_die "--trace: $(op_tail "${report_dir}/trace/require.log" 1)"
fi
if (( memory || host_memory )); then
  # shellcheck source=scripts/host-memory.sh
  source scripts/host-memory.sh || acc_die "scripts/host-memory.sh does not source"
  memory_require 2> "${report_dir}/memory/require.log" || acc_die "--memory: $(op_tail "${report_dir}/memory/require.log" 1)"
fi
if [[ ${vmm_backend} == cloud-hv ]]; then
  acc_require_cloud_hypervisor "${cloud_hypervisor}" "${kernel}"
  vmm_binary=${ACC_CLOUD_HYPERVISOR:-$(readlink -f "${cloud_hypervisor}")}
  vmm_kernel=${ACC_CLOUD_HYPERVISOR_KERNEL:-${ACC_KERNEL:-$(readlink -f "${kernel}")}}
  export ACC_TEMPLATE_BACKEND=cloud-hv
else
  acc_require_agentrun_runtime "${firecracker}" "${kernel}"
  vmm_binary=${ACC_FIRECRACKER:-$(readlink -f "${firecracker}")}
  vmm_kernel=${ACC_KERNEL:-$(readlink -f "${kernel}")}
  export ACC_TEMPLATE_BACKEND=firecracker
fi
acc_require_file "--tools" "${tools}"
if [[ -n ${rootfs} ]]; then
  acc_require_file "--rootfs" "${rootfs}"
else
  acc_require_file "--root-manifest" "${root_manifest}"
fi
[[ -z ${fetch_config} ]] || acc_require_file "--fetch-config" "${fetch_config}"
if [[ -n ${aio_layout} ]]; then
  [[ -x scripts/lab/kit-app-templates.sh ]] || acc_die "--aio names an OCI layout, whose kit scripts/lab/kit-app-templates.sh makes, which this tree lacks"
elif [[ -n ${aio_dir} ]]; then
  op_aio_kit_check
fi

# The knobs this copy keeps flag for flag but AgentRun has no setting for, each refused once here
# so that the cells still measure what they can.
(( ${prefault_threads:-0} > 0 )) && acc_unported "--prefault-threads ${prefault_threads}" \
  "an AgentRun memory device's page-cache fill has no limit of its own on its reads in flight, and the node file names none (remote.prefault_threads)"
(( ${prefault_threads_node:-0} > 0 )) && acc_unported "--prefault-threads-node ${prefault_threads_node}" \
  "an AgentRun remote process fixes its prefault reads in flight at 32, and the node file names no other (remote.prefault_threads_node)"
case ${ublk_copy} in
  ""|user) ;;
  *) acc_unported "--ublk-copy ${ublk_copy}" \
       "an AgentRun device moves its requests' data by the driver's user copy alone, with no buffer per tag to choose (remote_block.device.user_copy)" ;;
esac
case ${ublk_batch} in
  ""|off) ;;
  *) acc_unported "--ublk-batch ${ublk_batch}" \
       "an AgentRun device takes one command per tag and none of the driver's batch commands (remote_block.device.batch_io)" ;;
esac
for node in "${!node_memory_gib_of[@]}"; do
  acc_unported "${node}'s memory of ${node_memory_gib_of[${node}]} GiB (--node-memory-gib ${node}=${node_memory_gib_of[${node}]})" \
    "an AgentRun node reads the host's memory and takes no other size (capacity.memory.physical_mib)"
done
# The cycler's restores are the bench's, which name the cell's own memory backend: the device.
[[ -z ${cycler_memory} || ${cycler_memory} == device ]] || (( cycles <= 1 )) \
  || acc_unported "--cycler-memory ${cycler_memory}" "the bench restores the cycler's guests with the cell's own memory backend, and a restore names only the device"
# The steps the bench keeps the flags of but cannot run: passed to it, each would refuse every cell.
# Each reads what no record or route of the node answers; the reasons are the bench's own.
capture_lacks="it reads each capture's VMM, root writer and memory peak over the capture from the node's records, and no node route answers them: a sandbox's record names no VMM or cgroup leaf, its usage route reads only a running VMM (a pause's capture ends it), and a capture's publication status names no root writer"
(( cold_captures > 0 )) && acc_unported "--cold-captures ${cold_captures}" "${capture_lacks}"
(( verify_empty_base )) && acc_unported "--verify-empty-base" \
  "it reads whether each cold capture's restore on the consumer lies over the empty base, which needs --cold-captures, and a consumer's sandbox record names its memory base only as an artifact, never the empty base"
[[ -n ${capture_mode}${capture_cgroup}${capture_consumer_cgroup} ]] && (( cold_captures == 0 )) \
  && acc_unported "--capture-mode, --capture-cgroup and --capture-consumer-cgroup" "${capture_lacks}"
disk_outage_lacks="it reads, for each restored guest, the data directory its flat memory image and root lie in and its VMM's leaf under --outage-cgroup across the outage; a sandbox's record names neither its images' data directory nor its VMM, and its usage route answers only the VMM's own counters"
(( verify_disk_outage )) && acc_unported "--verify-disk-outage" "${disk_outage_lacks}"
[[ -n ${outage_cgroup} ]] && (( ! verify_disk_outage )) && acc_unported "--outage-cgroup ${outage_cgroup}" "${disk_outage_lacks}"
(( verify_flat_outage )) && acc_unported "--verify-flat-outage" \
  "it reads which flat memory image each restored guest reads from across the remote process's outage; a sandbox's record names no memory image (its memory base is an artifact) and no route of the node answers one"
(( verify_missing_outage )) && acc_unported "--verify-missing-outage" \
  "it reads which restored guests found their flat memory image missing across the remote process's outage; the node counts restores that found no image (agentrun_flat_memory_misses_total) but names no guest, and a sandbox's record names no memory image"
[[ -z ${registered_template}${registered_tenant} ]] && (( ! producer_probe_template )) \
  || acc_unported "--registered-template" \
    "its placed creates name the registered template as the cell registered it (its startups, object copies and lower manifests), which only the cell's control store answers (GET /internal/v1/templates/{owner}/{name}); the population runs no control store, and a standalone node answers no registered template (GET /v1/templates/{owner}/{name} is not found)"
[[ -z ${aio_dir} ]] \
  || acc_unported "--aio's registered templates" \
    "an AgentRun node registers a template only with the image manifests and object copies its registration recorded, which a name and a manifest digest do not carry"

# Ten loopback ports from the base: three APIs, three ingresses, the consumer's placement channel,
# the store and two range providers.
for (( port = port_base; port < port_base + 10; port++ )); do
  acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
done
for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  acc_reachable "${target}" || acc_die "${target} is not reachable; creates would be refused"
done
if [[ -n ${origin_endpoint} ]]; then
  origin_target=$(python3 -I -c '
import sys, urllib.parse
url = urllib.parse.urlsplit(sys.argv[1])
host = "[%s]" % url.hostname if ":" in (url.hostname or "") else url.hostname
print("%s:%s" % (host, url.port or (443 if url.scheme == "https" else 80)))' "${origin_endpoint}")
  acc_reachable "${origin_target}" || acc_die "${origin_endpoint} is not reachable"
fi
# Each node's incarnation, minted here: a restore names the incarnation of the node it is sent to.
for node in "${nodes[@]}"; do incarnation[${node}]=$(acc_uuid_v7); done
node_readahead_pages=$(( $(op_toml_get deploy/agentrund.example.toml remote memory_read_ahead_kib 2> /dev/null || echo 128) / 4 ))

# ---- the build ---------------------------------------------------------------------------------
if (( ! no_build )); then
  acc_note "building the release binaries (build.log)"
  {
    cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-cli \
      && cargo build --release -p agentrun-bench --bin agentrun-bench-origin-restore
  } > "${report_dir}/build.log" 2>&1 || acc_die "release build failed: $(op_tail "${report_dir}/build.log")"
fi
for binary in "${bin}/agentrund" "${bench}"; do
  [[ -x ${binary} ]] || acc_die "${binary} is not built"
done
if [[ -n ${rootfs} ]]; then
  for binary in "${bin}/agentrun-oci-template" "${bin}/agentrun-remote-image"; do
    [[ -x ${binary} ]] || acc_die "${binary} is not built; the rootfs becomes an overlay root through it"
  done
fi
# The VMM accounts (each VMM runs under one of its own) and the userfaultfd grant are made only
# when asked: agentrund --setup-host makes them.
if (( prepare_host )); then
  "${bin}/agentrund" --setup-host > "${report_dir}/setup-host.log" 2>&1 \
    || acc_die "agentrund --setup-host failed: $(op_tail "${report_dir}/setup-host.log")"
fi
acc_vmm_accounts
# Which build a number came from is part of the number.
{
  echo "profile: release"
  echo "commit: $(git rev-parse HEAD 2> /dev/null || echo unknown)"
  sha256sum "${bin}/agentrund" "${bench}" "${vmm_binary}" "${vmm_kernel}"
} > "${report_dir}/build.txt" 2>&1

# ---- the host before the run -------------------------------------------------------------------
acc_alone "at start" || acc_note "WARN the host is not this run's alone at start: every cell waits for the quiet gate"
op_ublk_list > "${report_dir}/ublk/before.tsv"

# ---- the scratch filesystem --------------------------------------------------------------------
# Restores are served over memory backings, whose pager sockets are the deepest the node binds.
export ACC_DATA_TAIL=consumer/data
export ACC_PAGED=1
acc_require_socket_fit "${mount_dir}"
acc_scratch_create_fs "${image}" "${mount_dir}" "${size}" "${scratch_fs}"
trap teardown EXIT
trap 'exit 130' INT TERM HUP

# ---- the disks ---------------------------------------------------------------------------------
# Each --node-dir is bound at <mount>/<node>, each --node-disk at <mount>/<node>-disk<i>: each must
# not exist yet, must be on a --scratch-fs filesystem, and no two may share a disk.
declare -A disk_user=()
scratch_disk=$(acc_disk_of "${mount_dir}")
[[ -z ${scratch_disk} ]] || disk_user[${scratch_disk}]="the scratch"
op_bind_disk() { # <name> <dir>
  local name=$1 dir=$2 parent disk fs
  [[ ! -e ${dir} ]] || acc_die "${dir} exists; a node's disk directory is made by the run"
  parent=$(dirname "${dir}")
  fs=$(findmnt -n -o FSTYPE --target "${parent}" 2> /dev/null)
  [[ ${fs} == "${scratch_fs}" ]] || acc_die "${dir} would be on ${fs:-no filesystem}, not --scratch-fs ${scratch_fs}"
  disk=$(acc_disk_of "${parent}")
  [[ -n ${disk} ]] || acc_die "cannot tell which disk ${parent} is on"
  [[ -z ${disk_user[${disk}]:-} ]] || acc_die "${dir} is on ${disk}, as ${disk_user[${disk}]} is: no two on one disk"
  disk_user[${disk}]=${dir}
  acc_scratch_bind "${name}" "${dir}" "${scratch_fs}"
}
for node in "${nodes[@]}"; do
  [[ -z ${node_dir_of[${node}]:-} ]] || op_bind_disk "${node}" "${node_dir_of[${node}]}"
  if [[ -n ${node_disks_of[${node}]:-} ]]; then
    i=0
    IFS=, read -r -a node_disk_list <<< "${node_disks_of[${node}]}"
    for dir in "${node_disk_list[@]}"; do
      i=$((i + 1))
      op_bind_disk "${node}-disk${i}" "${dir}"
    done
  fi
done
mkdir -p "${config_dir}" "${secrets_dir}" || acc_die "cannot make ${config_dir} and ${secrets_dir}"
if [[ -n ${origin_endpoint} ]]; then
  store_dir=""
elif [[ ${store_dir} != "${mount_dir}/store" ]]; then
  # A directory of the run's own under the one named, so nothing else there is touched.
  store_dir="${store_dir}/${store_name}"
fi
{
  printf 'what\tpath\tdisk\n'
  printf 'scratch\t%s\t%s\n' "${mount_dir}" "$(acc_disk_of "${mount_dir}")"
  if [[ -n ${store_dir} ]]; then
    mkdir -p "${store_dir}"
    printf 'store\t%s\t%s\n' "${store_dir}" "$( (( store_tmpfs )) && echo tmpfs || acc_disk_of "${store_dir}")"
  else
    printf 'store\t%s\t%s\n' "${store_endpoint}" external
  fi
  for node in "${nodes[@]}"; do
    mkdir -p "${mount_dir}/${node}"
    printf '%s\t%s\t%s\n' "${node}" "${mount_dir}/${node}" "$(acc_disk_of "${mount_dir}/${node}")"
    while read -r dir; do
      [[ -n ${dir} ]] && printf '%s-disk\t%s\t%s\n' "${node}" "${dir}" "$(acc_disk_of "${dir}")"
    done < <(op_disk_dirs "${node}")
  done
} > "${report_dir}/disks.tsv"

# ---- secrets and the tools drive ---------------------------------------------------------------
chmod 0700 "${secrets_dir}"
for node in "${nodes[@]}"; do op_provision_identity "${node}"; done
if [[ -n ${origin_endpoint} ]]; then
  store_user=${AWS_ACCESS_KEY_ID}
  printf '%s' "${AWS_SECRET_ACCESS_KEY}" > "${secrets_dir}/store-secret"
else
  store_user="agentrun-${run_tag}"
  acc_secret "${secrets_dir}/store-secret"
  printf 'MINIO_ROOT_USER=%s\nMINIO_ROOT_PASSWORD=%s\n' "${store_user}" "$(cat "${secrets_dir}/store-secret")" \
    > "${secrets_dir}/store.env"
fi
chmod 0600 "${secrets_dir}/store-secret" "${secrets_dir}/store.env" 2> /dev/null
# The origin's credentials, in the credential_process form a node reads from a file.
python3 -I - "${store_user}" "${secrets_dir}/store-secret" "${secrets_dir}/origin-credentials.json" <<'PY'
import json, os, sys

user, secret_file, out = sys.argv[1:4]
with open(secret_file, encoding="utf-8") as handle:
    secret = handle.read().strip()
document = {"Version": 1, "AccessKeyId": user, "SecretAccessKey": secret}
if os.environ.get("AWS_SESSION_TOKEN"):
    document["SessionToken"] = os.environ["AWS_SESSION_TOKEN"]
fd = os.open(out, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
with os.fdopen(fd, "w", encoding="utf-8") as handle:
    json.dump(document, handle)
PY
[[ -s ${secrets_dir}/origin-credentials.json ]] || acc_die "cannot write the origin's credentials"
acc_stage_tools "${tools}" "${mount_dir}"
[[ -n ${ACC_TOOLS:-} ]] || acc_die "the tools drive was not staged"
cp deploy/deny.always.example "${config_dir}/deny.always" || acc_die "cannot copy the deny set"

# ---- the rootfs --------------------------------------------------------------------------------
if [[ -n ${rootfs} ]]; then
  # A Linux guest starts only on an overlay root, on either backend.
  {
    cp --reflink=auto "${rootfs}" "${mount_dir}/rootfs.ext4" \
      && truncate -s "${disk_gib}G" "${mount_dir}/rootfs.ext4" \
      && { e2fsck -fy "${mount_dir}/rootfs.ext4"; (( $? < 4 )); } \
      && resize2fs "${mount_dir}/rootfs.ext4" \
      && chmod 0444 "${mount_dir}/rootfs.ext4"
  } > "${report_dir}/resize.log" 2>&1 || acc_die "the rootfs could not be grown to ${disk_gib} GiB: $(op_tail "${report_dir}/resize.log")"
  # Built into a directory of its own (it must not exist yet); with --template-cache a root encoded
  # before from the same bytes is copied from there.
  [[ -z ${template_cache} ]] || export AGENTRUN_OVERLAY_CACHE=${template_cache}/overlay-roots
  acc_overlay_root "${mount_dir}/rootfs.ext4" "${mount_dir}/overlay-root" "${bin}" > "${report_dir}/overlay-root.log" 2>&1 \
    || acc_die "the rootfs did not become an overlay root: $(op_tail "${report_dir}/overlay-root.log")"
else
  # A root encoded already, read where it lies: its objects sit beside its manifest.
  ACC_OVERLAY_MANIFEST=$(readlink -f "${root_manifest}")
  ACC_OVERLAY_OBJECTS=$(dirname "${ACC_OVERLAY_MANIFEST}")
  export ACC_OVERLAY_MANIFEST ACC_OVERLAY_OBJECTS
fi
[[ -n ${ACC_OVERLAY_MANIFEST:-} && -f ${ACC_OVERLAY_MANIFEST} ]] || acc_die "no overlay root manifest to name the template by"
acc_note "template acceptance: ${ACC_OVERLAY_MANIFEST}"

# ---- the application templates' kit, made from an OCI layout -----------------------------------
if [[ -n ${aio_layout} ]]; then
  acc_note "making the application templates' kit from ${aio_layout} (aio-kit.log)"
  # Under --template-cache the kit outlives the run, keyed by the layout and its knobs.
  kit_out=${template_cache:-${mount_dir}}/aio-kit
  kit_args=(--oci "${aio_layout}" --out "${kit_out}" --bin "${bin}" --tenant accept01)
  [[ -z ${aio_templates} ]] || kit_args+=(--templates "${aio_templates}")
  [[ -z ${aio_data_mib} ]] || kit_args+=(--data-mib "${aio_data_mib}")
  [[ -z ${aio_ready_secs} ]] || kit_args+=(--ready-secs "${aio_ready_secs}")
  [[ -z ${aio_settle_secs} ]] || kit_args+=(--settle-secs "${aio_settle_secs}")
  [[ -z ${dev_shm_mib} ]] || kit_args+=(--dev-shm-mib "${dev_shm_mib}")
  scripts/lab/kit-app-templates.sh "${kit_args[@]}" > "${report_dir}/aio-kit.log" 2>&1 \
    || acc_die "the application templates' kit was not made: $(op_tail "${report_dir}/aio-kit.log")"
  aio_dir=$(readlink -f "${kit_out}/current")
  op_aio_kit_check
fi

# ---- the node files and the host ---------------------------------------------------------------
for node in "${nodes[@]}"; do node_config "${node}" "${rootfs_sources[0]}"; done
(( ! remote_kill && ! control_kill && ! verify_control_outage )) || op_outage_scripts
op_remote_pid_script

# ---- the nodes ---------------------------------------------------------------------------------
op_nodes_start "${rootfs_sources[0]}"

# ---- the matrix --------------------------------------------------------------------------------
for rootfs_source in "${rootfs_sources[@]}"; do
  [[ ${rootfs_source} == "${nodes_source}" ]] || op_nodes_restart "${rootfs_source}"
  for realization in "${realizations[@]}"; do
    # Any realization lets the node choose from both, as an API server's create asks; a remote
    # root is always served, its only one.
    if [[ ${rootfs_source} == remote && ${realization} == assembled ]]; then
      acc_note "rootfs=remote realization=${realization}: a remote root is always served; skipped"
      continue
    fi
    for memory_backend in "${memory_backends[@]}"; do
      if [[ ${memory_backend} != device ]]; then
        if [[ ${unported_backends} != *" ${memory_backend} "* ]]; then
          unported_backends+="${memory_backend} "
          acc_unported "memory=${memory_backend}" "a restore names only the device memory backend"
        fi
        continue
      fi
      for mem in "${mem_sizes[@]}"; do
        for rtt in "${rtts[@]}"; do
          for loss in "${losses[@]}"; do
            [[ -z ${origin_endpoint} ]] || acc_note "the external origin's link is its own: rtt=${rtt}ms loss=${loss}% name the cell only"
            run_cell "${rootfs_source}" "${realization}" "${memory_backend}" "${mem}" "${rtt}" "${loss}"
          done
        done
      done
    done
  done
done
(( cells_run > 0 )) || acc_fail "the matrix ran no cell"

# ---- the tables --------------------------------------------------------------------------------
write_tables
acc_note "populations.tsv: $(( $(wc -l < "${report_dir}/populations.tsv") - 1 )) cell(s); fetch.tsv: the consumer's read path"
# The teardown runs on exit and prints the verdict.
exit 0
