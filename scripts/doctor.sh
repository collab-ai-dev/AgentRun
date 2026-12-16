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
else
    args=(--doctor --json)
    [ -z "${config}" ] || args+=(--config "${config}")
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
