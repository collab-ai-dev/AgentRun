#!/usr/bin/env bash
# Qualifies this host for AgentRun nodes and drills, and prints a JSON report. Run it before
# anything else on a new machine; every drill runs it before it makes its node.
#
# usage: scripts/doctor.sh [--config FILE] [--quiet]
#
# Each check prints one line to standard error, PASS, WARN or FAIL with what it found; the JSON
# report goes to standard output: {"passed", "host", "checks": [{name, status, detail}],
# "agentrund": <the node's own doctor report, or null>}. Exit 0 when nothing failed, 1 when any
# check failed, 2 on a usage error.
#
# Environment (each optional):
#   AGENTRUN_CONFIG          a node file; the node's own doctor reads its settings (--config wins)
#                            and runs only with one: without it, it would judge settings no node has
#   AGENTRUN_DATA_DIR        the node's data directory [/var/lib/agentrun]
#   AGENTRUN_ARTIFACT_ROOT   the node's artifact root [<data dir>/artifacts]
#   AGENTRUN_ACCEPTANCE_BIN  where agentrund is [${CARGO_TARGET_DIR:-<tree>/target}/release]
#   AGENTRUN_FIRECRACKER, AGENTRUN_KERNEL, AGENTRUN_CLOUD_HYPERVISOR   checked when set
#
# A drill runs it with the deployment's own values stripped, because its node has no
# configuration yet:
#   env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR=<mount>/node AGENTRUN_ARTIFACT_ROOT=<mount>/artifacts \
#     scripts/doctor.sh
set -euo pipefail
export LC_ALL=C

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
config=${AGENTRUN_CONFIG:-}
quiet=0
while [ $# -gt 0 ]; do
    case "$1" in
        --config) [ $# -ge 2 ] || { echo "usage: $0 [--config FILE] [--quiet]" >&2; exit 2; }; config=$2; shift 2 ;;
        --quiet) quiet=1; shift ;;
        *) echo "usage: $0 [--config FILE] [--quiet]" >&2; exit 2 ;;
    esac
done
data_dir=${AGENTRUN_DATA_DIR:-/var/lib/agentrun}
artifact_root=${AGENTRUN_ARTIFACT_ROOT:-${data_dir}/artifacts}
bin=${AGENTRUN_ACCEPTANCE_BIN:-${CARGO_TARGET_DIR:-${root}/target}/release}

checks=$(mktemp)
node_report=$(mktemp)
trap 'rm -f "${checks}" "${node_report}"' EXIT
failed=0

# record <PASS|WARN|FAIL> <name> <detail>
record() {
    printf '%s\t%s\t%s\n' "$1" "$2" "$3" >> "${checks}"
    [ "$1" = FAIL ] && failed=$((failed + 1))
    if [ "${quiet}" -eq 0 ] || [ "$1" != PASS ]; then
        printf '%s %s: %s\n' "$1" "$2" "$3" >&2
    fi
    return 0
}

# The system, its kernel and whether it is a guest itself.
os=$(uname -s)
arch=$(uname -m)
release=$(uname -r)
if [ "${os}" != Linux ]; then
    record FAIL os "${os}: nodes run on Linux only"
else
    record PASS os "Linux ${release} on ${arch}"
fi
case "${arch}" in
    x86_64 | aarch64) record PASS arch "${arch}" ;;
    *) record FAIL arch "${arch}: nodes run on x86_64 and aarch64 only" ;;
esac
if [ "${os}" = Linux ]; then
    major=${release%%.*}
    rest=${release#*.}
    minor=${rest%%.*}
    if [[ "${major}" =~ ^[0-9]+$ ]] && [[ "${minor}" =~ ^[0-9]+$ ]] && { [ "${major}" -gt 6 ] || { [ "${major}" -eq 6 ] && [ "${minor}" -ge 1 ]; }; }; then
        record PASS kernel "${release}"
    else
        record FAIL kernel "${release}: ublk, io_uring and the memory paths need 6.1 or later"
    fi
    virt=$(systemd-detect-virt 2>/dev/null || true)
    if [ -n "${virt}" ] && [ "${virt}" != none ]; then
        record WARN nested "this host is itself a ${virt} guest: its numbers are not authoritative"
    else
        record PASS nested "a bare-metal host"
    fi
fi

# A device the node opens: present, a character device, and open for reading and writing.
device() { # <name> <path> <why>
    if [ -c "$2" ] && [ -r "$2" ] && [ -w "$2" ]; then
        record PASS "$1" "$2"
    elif [ -c "$2" ]; then
        record FAIL "$1" "$2 is there but this account cannot open it: $3"
    else
        record FAIL "$1" "$2 is missing: $3"
    fi
}
if [ "${os}" = Linux ]; then
    device kvm /dev/kvm "every guest is a KVM guest"
    device vhost-vsock /dev/vhost-vsock "the agent's channel is vsock"
    device tun /dev/net/tun "a guest's network is a TAP device"
    device ublk /dev/ublk-control "served disks and memory are ublk devices (modprobe ublk_drv)"
    if [ -c /dev/userfaultfd ]; then
        device userfaultfd /dev/userfaultfd "a restore over a memory backing faults through it"
    elif [ "$(cat /proc/sys/vm/unprivileged_userfaultfd 2>/dev/null || echo 0)" = 1 ]; then
        record WARN userfaultfd "no /dev/userfaultfd; the syscall is open to every account"
    else
        record FAIL userfaultfd "no /dev/userfaultfd and the syscall is closed to unprivileged accounts (agentrund --setup-host grants it)"
    fi
    if [ "$(cat /proc/sys/kernel/io_uring_disabled 2>/dev/null || echo 0)" = 0 ]; then
        record PASS io_uring "enabled"
    else
        record FAIL io_uring "kernel.io_uring_disabled is $(cat /proc/sys/kernel/io_uring_disabled)"
    fi
    if [ -f /sys/fs/cgroup/cgroup.controllers ]; then
        controllers=$(cat /sys/fs/cgroup/cgroup.controllers)
        missing=
        for c in cpu memory io pids cpuset; do
            [[ " ${controllers} " == *" ${c} "* ]] || missing="${missing} ${c}"
        done
        if [ -z "${missing}" ]; then
            record PASS cgroup2 "${controllers}"
        else
            record FAIL cgroup2 "the unified hierarchy lacks:${missing}"
        fi
    else
        record FAIL cgroup2 "/sys/fs/cgroup is not the unified (v2) hierarchy"
    fi
    if command -v nft > /dev/null 2>&1; then
        if nft list tables > /dev/null 2>&1; then
            record PASS nf_tables "nft $(nft --version 2>/dev/null | awk '{print $2}')"
        else
            record WARN nf_tables "nft cannot list the tables as this account (a node runs as root)"
        fi
    else
        record FAIL nf_tables "nft is not installed"
    fi
fi

# The host tools the drills and the node call.
missing=
for tool in ip nft curl python3 flock setpriv losetup mkfs.ext4 mount fuser ss jq sha256sum systemctl; do
    command -v "${tool}" > /dev/null 2>&1 || missing="${missing} ${tool}"
done
if [ -z "${missing}" ]; then
    record PASS tools "every host tool is installed"
else
    record FAIL tools "missing:${missing}"
fi

# A template publication builds its writable disk with a mkfs.ext4 that reads a tar stream
# itself (e2fsprogs from 1.47.1, built with libarchive). An older one makes every other disk and
# fails only a publication, after its guest was frozen: a warning, with what to install.
if command -v mkfs.ext4 > /dev/null 2>&1 && command -v tar > /dev/null 2>&1; then
    probe=$(mktemp -d "${TMPDIR:-/tmp}/doctor-mkfs.XXXXXX")
    mkdir "${probe}/tree" && : > "${probe}/tree/probe"
    tar -C "${probe}/tree" -cf "${probe}/tree.tar" .
    truncate -s 16M "${probe}/disk.img"
    if mkfs.ext4 -q -F -b 4096 -d "${probe}/tree.tar" "${probe}/disk.img" > /dev/null 2>&1; then
        record PASS mkfs-tar "$(command -v mkfs.ext4) reads a tar stream"
    else
        record WARN mkfs-tar "$(command -v mkfs.ext4) ($(mkfs.ext4 -V 2>&1 | head -n 1)) reads no tar stream: no template is published from a sandbox until e2fsprogs 1.47.1 or newer, built with libarchive, is first on PATH"
    fi
    rm -rf "${probe}"
fi

# A directory the node writes: where it is, its filesystem, its free space, and whether each VMM
# account can pass through it (a mode 0750 ancestor shuts them out).
directory() { # <name> <dir> <socket-depth>
    local name=$1 dir=$2 depth=$3 probe
    probe=${dir}
    while [ ! -e "${probe}" ] && [ "${probe}" != / ]; do
        probe=$(dirname "${probe}")
    done
    local fstype avail
    fstype=$(stat -f -c %T "${probe}" 2>/dev/null || echo unknown)
    avail=$(df -Pk "${probe}" 2>/dev/null | awk 'NR == 2 {print int($4 / 1048576)}')
    case "${fstype}" in
        ext2/ext3 | ext4 | xfs | btrfs) record PASS "${name}" "${dir} on ${fstype}, ${avail:-?} GiB free" ;;
        tmpfs) record WARN "${name}" "${dir} is on tmpfs: a node's images would hold memory" ;;
        *) record WARN "${name}" "${dir} is on ${fstype}: nodes run on ext4, XFS or btrfs" ;;
    esac
    if [ -n "${avail}" ] && [ "${avail}" -lt 16 ]; then
        record WARN "${name}-space" "${dir} has ${avail} GiB free"
    fi
    local closed=
    local walk=${probe}
    while [ "${walk}" != / ]; do
        local mode
        mode=$(stat -c %a "${walk}" 2>/dev/null || echo 0)
        (((8#${mode} & 8#001) != 0)) || closed="${walk} (${mode})"
        walk=$(dirname "${walk}")
    done
    if [ -n "${closed}" ]; then
        record FAIL "${name}-traverse" "a VMM account cannot pass through ${closed}"
    else
        record PASS "${name}-traverse" "every ancestor of ${probe} is searchable"
    fi
    if [ "${depth}" -gt 0 ]; then
        # A guest's socket: <dir>/vms/<30-byte id>/vsock.sock_<10 digits>, at most 107 bytes.
        local longest=$((${#dir} + 10 + 30 + 12 + 10))
        if [ "${longest}" -le 107 ]; then
            record PASS "${name}-socket" "a guest's socket path is ${longest} bytes"
        else
            record FAIL "${name}-socket" "a guest's socket path would be ${longest} bytes; a unix socket path holds 107"
        fi
    fi
}
directory data-dir "${data_dir}" 1
directory artifact-root "${artifact_root}" 0

# The nearest directory of a path that exists.
existing() { # <path>
    local probe=$1
    while [ ! -e "${probe}" ] && [ "${probe}" != / ]; do
        probe=$(dirname "${probe}")
    done
    printf '%s\n' "${probe}"
}

# The data directory and the artifact store share hard links: an artifact is linked into a
# node's images, never copied. Where both exist and this account writes both, a real link is
# made and removed; otherwise their filesystems are compared.
storage_links() {
    local data artifacts
    data=$(existing "${data_dir}")
    artifacts=$(existing "${artifact_root}")
    if [ "$(stat -c %d "${data}" 2>/dev/null)" != "$(stat -c %d "${artifacts}" 2>/dev/null)" ]; then
        record FAIL storage-links "${data_dir} and ${artifact_root} are on different filesystems: no hard link joins them"
        return
    fi
    if [ "${data}" != "${data_dir}" ] || [ "${artifacts}" != "${artifact_root}" ] \
        || [ ! -w "${data_dir}" ] || [ ! -w "${artifact_root}" ]; then
        record PASS storage-links "one filesystem (not linked: the directories are not both there and writable)"
        return
    fi
    local probe
    probe=$(mktemp "${data_dir}/.doctor-link.XXXXXX" 2>/dev/null) || {
        record FAIL storage-links "${data_dir} takes no new file"
        return
    }
    if ln "${probe}" "${artifact_root}/$(basename "${probe}")" 2>/dev/null; then
        record PASS storage-links "a file of ${data_dir} links into ${artifact_root}"
    else
        record FAIL storage-links "a file of ${data_dir} does not link into ${artifact_root} (a bind mount between them?)"
    fi
    rm -f "${probe}" "${artifact_root}/$(basename "${probe}")"
}

if [ "${os}" = Linux ]; then
    # The EROFS images the node and the image tools write need erofs-utils 1.9.4.
    if command -v mkfs.erofs > /dev/null 2>&1; then
        erofs_version=$(mkfs.erofs -V 2>&1 | head -1 | grep -oE '[0-9]+\.[0-9]+(\.[0-9]+)?' | head -1 || true)
        if [ -n "${erofs_version}" ] && [ "$(printf '%s\n1.9.4\n' "${erofs_version}" | sort -V | head -1)" = 1.9.4 ]; then
            record PASS erofs-utils "mkfs.erofs ${erofs_version}"
        else
            record FAIL erofs-utils "mkfs.erofs ${erofs_version:-of no version}: 1.9.4 or later is needed"
        fi
    else
        record FAIL erofs-utils "mkfs.erofs is not installed: erofs-utils 1.9.4 or later is needed"
    fi

    storage_links

    # A coarse screen only: the soft-dirty bits a snapshot's dirty pages are read from.
    if [ -e /proc/self/clear_refs ]; then
        record PASS soft-dirty "/proc/self/clear_refs is there"
    else
        record FAIL soft-dirty "no /proc/self/clear_refs: the kernel tracks no soft-dirty pages"
    fi

    # Every VM creation builds KVM's NX-huge-page recovery thread and waits for it, behind an RCU
    # grace period: on a large host it is over half of a snapshot restore. Only the literal
    # `never` stops the thread (`N` turns the mitigation off and still builds it); on a CPU that
    # iTLB multihit can reach the thread is the mitigation, so there is nothing to advise.
    nx_huge_pages=$(cat /sys/module/kvm/parameters/nx_huge_pages 2>/dev/null || true)
    multihit=$(cat /sys/devices/system/cpu/vulnerabilities/itlb_multihit 2>/dev/null || true)
    if [ -z "${nx_huge_pages}" ]; then
        :
    elif [ "${nx_huge_pages}" = never ]; then
        record PASS nx-huge-pages "kvm.nx_huge_pages=never: no recovery thread per VM"
    elif [ "${multihit}" = "Not affected" ]; then
        record WARN nx-huge-pages "every VM creation waits for an NX-huge-page recovery thread (kvm.nx_huge_pages=${nx_huge_pages}) that does no work on this CPU (itlb_multihit: Not affected); agentrund --setup-host installs nx_huge_pages=never for the next load of kvm"
    else
        record PASS nx-huge-pages "kvm.nx_huge_pages=${nx_huge_pages} is this CPU's mitigation (itlb_multihit: ${multihit:-unknown})"
    fi

    # Which KVM: a PVM host runs its guests as page-table-isolated processes, under a kernel of
    # its own, and Meltdown's state says what isolation the host kernel pays for.
    meltdown=$(cat /sys/devices/system/cpu/vulnerabilities/meltdown 2>/dev/null || echo unknown)
    if [ -d /sys/module/kvm_pvm ]; then
        record WARN kvm-pvm "kvm_pvm is loaded: guests need a PVM guest kernel and their numbers are not hardware virtualization's (meltdown: ${meltdown})"
    else
        kvm_module=none
        for module in kvm_intel kvm_amd kvm; do
            if [ -d "/sys/module/${module}" ]; then kvm_module=${module}; break; fi
        done
        record PASS kvm-pvm "no kvm_pvm; KVM is ${kvm_module} (meltdown: ${meltdown})"
    fi

    # A forward chain of another table whose policy drops: a packet must pass every base chain of
    # its hook, so it drops guest traffic the hub's own chains accept, unless a rule of that table
    # admits the uplink's root end (av...) in both directions.
    if command -v nft > /dev/null 2>&1 && nft list tables > /dev/null 2>&1; then
        dropping=$(nft list ruleset 2>/dev/null | awk '
            /^table / { table = $2 " " $3 }
            /^[[:space:]]*chain / { chain = $2 }
            /hook forward/ && /policy drop/ { if (table !~ / ar_/) drops[table] = table "/" chain }
            /^[[:space:]]*iifname "av[^ ]*" (counter packets [0-9]+ bytes [0-9]+ )?accept/ { from[table] = 1 }
            /^[[:space:]]*oifname "av[^ ]*" (counter packets [0-9]+ bytes [0-9]+ )?accept/ { to[table] = 1 }
            END { for (table in drops) if (!(from[table] && to[table])) print drops[table] }
        ' | sort | paste -sd ' ' - || true)
        if [ -n "${dropping}" ]; then
            record WARN foreign-forward "a forward chain of another table drops by policy: ${dropping}; guest traffic forwarded by this host stops there until it admits the uplink's root end in both directions (beside Docker: iptables -I DOCKER-USER -i av+ -j ACCEPT and iptables -I DOCKER-USER -o av+ -j ACCEPT; ip6tables for IPv6)"
        else
            record PASS foreign-forward "no foreign forward chain drops the uplink's traffic by policy"
        fi
    fi

    # The kernel limits agentrund --setup-host raises and keeps (its sysctl file): a node meets
    # the kernel's own below them. A warning, not a failure: the node checks what its
    # configuration needs at its start.
    for setting in vm.max_map_count:1048576 \
        net.ipv4.neigh.default.gc_thresh2:16384 net.ipv4.neigh.default.gc_thresh3:32768 \
        net.ipv6.neigh.default.gc_thresh2:65536 net.ipv6.neigh.default.gc_thresh3:131072; do
        key=${setting%%:*}
        recommended=${setting##*:}
        value=$(cat "/proc/sys/${key//.//}" 2>/dev/null || true)
        if ! [[ "${value}" =~ ^[0-9]+$ ]]; then
            record WARN "${key}" "unreadable"
        elif [ "${value}" -lt "${recommended}" ]; then
            if [ "${key}" = vm.max_map_count ]; then
                record WARN "${key}" "${value} maps a guest of at most $(( value > 1024 ? (value - 1024) / 4096 : 0 )) GiB privately; ${recommended} is what agentrund --setup-host sets (or: sysctl -w ${key}=${recommended})"
            else
                record WARN "${key}" "${value} is below the ${recommended} the node's sysctl file sets (agentrund --setup-host)"
            fi
        else
            record PASS "${key}" "${value}"
        fi
    done

    # The connection tracking table: 512 entries for each network slot of the node's default 4,096.
    # 0 is no limit. A module that is not loaded has no setting yet.
    tracked=$(cat /proc/sys/net/netfilter/nf_conntrack_max 2>/dev/null || true)
    if ! [[ "${tracked}" =~ ^[0-9]+$ ]]; then
        record WARN net.netfilter.nf_conntrack_max "unreadable: nf_conntrack is not loaded (agentrund --setup-host loads it at boot and sets it)"
    elif [ "${tracked}" -ne 0 ] && [ "${tracked}" -lt 2097152 ]; then
        record WARN net.netfilter.nf_conntrack_max "${tracked} is below 2097152, 512 for each of 4,096 network slots: past it the kernel drops new connections of every guest (agentrund --setup-host sets what the node's own slots need)"
    else
        record PASS net.netfilter.nf_conntrack_max "${tracked}"
    fi

    # A mode, not an amount: 1 lets a new connection take the port of a closed one.
    reuse=$(cat /proc/sys/net/ipv4/tcp_tw_reuse 2>/dev/null || true)
    if [ "${reuse}" = 1 ]; then
        record PASS net.ipv4.tcp_tw_reuse "${reuse}"
    else
        record WARN net.ipv4.tcp_tw_reuse "${reuse:-unreadable}, not 1: all guests of the host together open about 470 connections a second to one address and port (agentrund --setup-host sets it)"
    fi

    # The groups that may open a ping socket, which is how an egress worker sends a guest's pings.
    # The kernel's own "1 0" is none.
    read -r first last < /proc/sys/net/ipv4/ping_group_range 2>/dev/null || true
    if ! [[ "${first:-}" =~ ^[0-9]+$ && "${last:-}" =~ ^[0-9]+$ ]]; then
        record WARN net.ipv4.ping_group_range "unreadable"
    elif [ "${first}" -le "${last}" ]; then
        record PASS net.ipv4.ping_group_range "${first} ${last}"
    else
        record WARN net.ipv4.ping_group_range "${first} ${last} names no group: no guest's ping is answered (agentrund --setup-host sets it)"
    fi

    # The ublk device limit: every served disk and memory device of a restore burst is one.
    recommended_ublks=8192
    ublks_max=$(cat /sys/module/ublk_drv/parameters/ublks_max 2>/dev/null || true)
    if [[ "${ublks_max}" =~ ^[0-9]+$ ]]; then
        if [ "${ublks_max}" -lt "${recommended_ublks}" ]; then
            record WARN ublks-max "ublk_drv's ublks_max is ${ublks_max}, below ${recommended_ublks}: a burst of restores meets device refusals (agentrund --setup-host installs ublks_max=${recommended_ublks} for the next load of ublk_drv)"
        else
            record PASS ublks-max "${ublks_max}"
        fi
    elif grep -qs "ublks_max=${recommended_ublks}" /etc/modprobe.d/agentrun-ublk.conf; then
        record PASS ublks-max "ublk_drv is not loaded; it loads with ublks_max=${recommended_ublks}"
    else
        record WARN ublks-max "ublk_drv is not loaded and no modprobe file raises its limit of 64 devices (agentrund --setup-host)"
    fi

    # The files that keep networkd and udev's programs off the node's links and disks.
    if [ -x /usr/lib/systemd/systemd-networkd ] || [ -x /lib/systemd/systemd-networkd ]; then
        if [ -f /etc/systemd/network/10-agentrun-uplink.network ]; then
            record PASS networkd "the uplink is unmanaged"
        else
            record WARN networkd "networkd is installed and no /etc/systemd/network/10-agentrun-uplink.network leaves the uplink alone (agentrund --setup-host)"
        fi
    else
        record PASS networkd "networkd is not installed"
    fi
    if [ -f /etc/udev/rules.d/59-agentrun.rules ]; then
        record PASS udevd "the node's udev rules are installed"
    else
        record WARN udevd "no /etc/udev/rules.d/59-agentrun.rules: udev probes and watches every ublk disk and uplink (agentrund --setup-host)"
    fi
fi

# The host accounts the units run as.
sysusers="${root}/deploy/systemd/agentrun.sysusers.conf"
if [ -f "${sysusers}" ]; then
    absent=
    while read -r kind name _rest; do
        case "${kind}" in u | g) ;; *) continue ;; esac
        if [ "${kind}" = u ]; then
            getent passwd "${name}" > /dev/null 2>&1 || absent="${absent} ${name}"
        else
            getent group "${name}" > /dev/null 2>&1 || absent="${absent} ${name}"
        fi
    done < <(grep -v '^[[:space:]]*#' "${sysusers}" | grep -v '^[[:space:]]*$')
    if [ -z "${absent}" ]; then
        record PASS accounts "every account and group of the units exists"
    else
        record WARN accounts "missing:${absent} (agentrund --setup-host makes them)"
    fi
fi

# Limits and load.
nofile=$(ulimit -Hn)
if [ "${nofile}" = unlimited ] || [ "${nofile}" -ge 1048576 ]; then
    record PASS nofile "hard limit ${nofile}"
else
    record WARN nofile "hard limit ${nofile}: a node of many guests wants 1048576"
fi
if [ -r /proc/loadavg ]; then
    load=$(cut -d' ' -f1 /proc/loadavg)
    if awk -v l="${load}" 'BEGIN {exit !(l < 40)}'; then
        record PASS load "1-minute load ${load}"
    else
        record WARN load "1-minute load ${load}: a measurement here is not quiet"
    fi
fi
if [ -r /proc/meminfo ]; then
    avail=$(awk '/^MemAvailable:/ {print int($2 / 1048576)}' /proc/meminfo)
    record PASS memory "${avail} GiB available"
fi
thp=$(cat /sys/kernel/mm/transparent_hugepage/enabled 2>/dev/null || true)
[ -z "${thp}" ] || record PASS transparent-hugepages "${thp}"

# The VMM and kernel the runtime profile names.
for pair in "firecracker:${AGENTRUN_FIRECRACKER:-}" "kernel:${AGENTRUN_KERNEL:-}" "cloud-hypervisor:${AGENTRUN_CLOUD_HYPERVISOR:-}"; do
    name=${pair%%:*}
    path=${pair#*:}
    [ -n "${path}" ] || continue
    if [ ! -f "${path}" ]; then
        record FAIL "${name}" "${path} does not exist"
    elif [ -L "${path}" ]; then
        record WARN "${name}" "${path} is a symlink; drills take the published file itself"
    elif [[ "$(basename "${path}")" == *-sha256-* ]]; then
        record PASS "${name}" "${path}"
    else
        record WARN "${name}" "${path} does not name the digests it was built from"
    fi
done

# The node's own doctor: every host capability, with the choice the node would make.
agentrund=
if [ -x "${bin}/agentrund" ]; then
    agentrund="${bin}/agentrund"
elif command -v agentrund > /dev/null 2>&1; then
    agentrund=$(command -v agentrund)
fi
if [ -z "${agentrund}" ]; then
    record WARN agentrund "no agentrund in ${bin} or on PATH: the node's own doctor did not run"
elif [ -z "${config}" ]; then
    # Without a node file the node's doctor judges its defaults: no binaries, no VMM account, no
    # network profile, which every host refuses. A drill runs it with the file it then writes.
    record WARN agentrund "no node file is named: the node's own doctor did not run"
else
    args=(--doctor --json --config "${config}")
    status=0
    "${agentrund}" "${args[@]}" > "${node_report}" 2> "${node_report}.err" || status=$?
    if ! python3 -I -c 'import json, sys; json.load(open(sys.argv[1]))' "${node_report}" 2> /dev/null; then
        record FAIL agentrund "${agentrund} --doctor answered no report: $(tail -1 "${node_report}.err" 2>/dev/null)"
        : > "${node_report}"
    else
        while IFS=$'\t' read -r kind name detail; do
            record "${kind}" "${name}" "${detail}"
        done < <(python3 -I - "${node_report}" <<'PY'
import json, sys
report = json.load(open(sys.argv[1], encoding="utf-8"))
for row in report.get("capabilities", []):
    name = "node:" + str(row.get("capability"))
    detail = f'{row.get("kind")} {row.get("choice")}: {row.get("found")}'
    if row.get("refused"):
        print(f"FAIL\t{name}\t{detail}; without it: {row.get('without')}")
    elif row.get("kind") == "required" or row.get("enabled"):
        print(f"PASS\t{name}\t{detail}")
    else:
        print(f"WARN\t{name}\t{detail} (disabled)")
for warning in report.get("warnings", []):
    print(f"WARN\tnode:warning\t{warning}")
PY
        )
        [ "${status}" -eq 0 ] || record FAIL agentrund "${agentrund} --doctor refuses this host"
    fi
    rm -f "${node_report}.err"
fi

# The report.
python3 -I - "${checks}" "${node_report}" "${failed}" <<'PY'
import json, os, platform, sys
checks = []
with open(sys.argv[1], encoding="utf-8") as table:
    for row in table:
        status, name, detail = row.rstrip("\n").split("\t", 2)
        checks.append({"name": name, "status": status, "detail": detail})
node = None
if os.path.getsize(sys.argv[2]) > 0:
    with open(sys.argv[2], encoding="utf-8") as handle:
        node = json.load(handle)
print(json.dumps({
    "passed": int(sys.argv[3]) == 0,
    "host": {"name": platform.node(), "system": platform.system(), "release": platform.release(),
             "machine": platform.machine(), "cpus": os.cpu_count()},
    "checks": checks,
    "agentrund": node,
}, indent=2))
PY

if [ "${failed}" -gt 0 ]; then
    echo "doctor: ${failed} check(s) failed" >&2
    exit 1
fi
echo "doctor: the host qualifies" >&2
exit 0
