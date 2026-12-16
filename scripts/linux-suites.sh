#!/usr/bin/env bash
# The privileged Linux suites of one tree, run last and alone: every test that needs root or a
# kernel feature (scripts/privileged-tests.sh: ublk, userfaultfd, nf_tables and network
# namespaces, cgroup v2, the VMM binaries, EROFS mounts, the host probes, then the engine's tests
# on ext4, XFS and btrfs), and then a check that they left the host as they found it.
#
# usage: scripts/linux-suites.sh [--tree DIR] [--out DIR] [--allow-skips] [--load-modules]
#
#   --tree DIR       the checkout whose suites run (default: the one holding this script)
#   --out DIR        the report directory (default <tree>/target/linux-suites/<UTC date-time>)
#   --allow-skips    a test that skips itself for a missing feature does not fail its suite (on a
#                    host qualified to run them none may skip)
#   --load-modules   load ublk_drv, vsock_loopback and erofs first, as a hosted runner must
#
# They make and tear down host network state of their own (namespaces, links, nft tables) and
# ublk devices, so a runner runs them after every drill has ended and beside nothing. What else
# runs nodes on the host is noted, not refused: the suites name their own state by their process.
#
# The runtime profile's variables are given to the tests under the names they read:
# AGENTRUN_FIRECRACKER and AGENTRUN_KERNEL become AGENTRUN_FIRECRACKER_BINARY and _KERNEL,
# AGENTRUN_CLOUD_HYPERVISOR becomes AGENTRUN_CLOUD_HYPERVISOR_BINARY, and a static busybox
# (AGENTRUN_BUSYBOX, or the host's) becomes AGENTRUN_TEST_STATIC_BINARY.
#
# Report: suites.tsv (suite, ok/FAIL, detail), privileged.log, host-before/ and host-after/, and
# summary.txt whose last line is the RESULT. Exit 0 when every suite passed and nothing was left
# behind, 1 otherwise, 2 on a usage error or a host that cannot run them.
set -euo pipefail
export LC_ALL=C

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
tree=$(cd "${here}/.." && pwd)
out=
allow_skips=0
load_modules=0

usage() {
    sed -n '/^# usage:/,/^#   --load-modules/{s/^# \{0,1\}//;p;}' "$0" >&2
    exit 2
}
while [ $# -gt 0 ]; do
    case "$1" in
        --tree) [ $# -ge 2 ] || usage; tree=$2; shift 2 ;;
        --out) [ $# -ge 2 ] || usage; out=$2; shift 2 ;;
        --allow-skips) allow_skips=1; shift ;;
        --load-modules) load_modules=1; shift ;;
        -h | --help) usage ;;
        *) echo "linux-suites.sh: unknown argument: $1" >&2; usage ;;
    esac
done

suites_die() {
    echo "linux-suites.sh: $*" >&2
    exit 2
}
[ "$(uname -s)" = Linux ] || suites_die "the privileged suites run on Linux only"
[ -d "${tree}" ] || suites_die "--tree ${tree} is not a directory"
tree=$(cd "${tree}" && pwd)
[ -x "${tree}/scripts/privileged-tests.sh" ] || suites_die "${tree} has no scripts/privileged-tests.sh"
command -v cargo > /dev/null 2>&1 || suites_die "cargo is not on PATH"
sudo -n true 2> /dev/null || suites_die "sudo must run without a password"

if [ -z "${out}" ]; then
    out="${tree}/target/linux-suites/$(TZ=UTC0 printf '%(%Y%m%dT%H%M%SZ)T' -1)"
fi
mkdir -p "${out}"
out=$(cd "${out}" && pwd)
summary="${out}/summary.txt"
table="${out}/suites.tsv"
: > "${summary}"
: > "${table}"
failures=0

line() { printf '%s %s\n' "$(printf '%(%H:%M:%S)T' -1)" "$*" | tee -a "${summary}"; }
row() { # <suite> <ok|FAIL> <detail>
    printf '%s\t%s\t%s\n' "$1" "$2" "$3" >> "${table}"
    if [ "$2" = ok ]; then
        line "PASS $1: $3"
    else
        line "FAIL $1: $3"
        failures=$((failures + 1))
    fi
}

line "linux suites of ${tree} at $(git -C "${tree}" rev-parse HEAD 2> /dev/null || echo unknown)"

# What else runs nodes here: noted, since the suites' own state is named by their process.
if [ -f "${here}/acceptance-lib.sh" ]; then
    # shellcheck source=/dev/null
    (
        set +eu
        . "${here}/acceptance-lib.sh"
        [ ! -f "${here}/acceptance-env.sh" ] || . "${here}/acceptance-env.sh"
        acc_host_others
    ) 2> /dev/null | while IFS= read -r other; do
        [ -z "${other}" ] || line "WARN not alone on this host at start: ${other}"
    done || true
fi

# The host's state the suites may leave behind, one sorted list per kind.
snapshot() { # <dir>
    local dir=$1
    mkdir -p "${dir}"
    sudo -n ip netns list 2> /dev/null | awk '{print $1}' | sort -u > "${dir}/netns" || true
    sudo -n ip -o link show 2> /dev/null | awk -F': ' '{print $2}' | cut -d@ -f1 | sort -u > "${dir}/links" || true
    sudo -n nft list tables 2> /dev/null | sort -u > "${dir}/nft" || true
    { ls /sys/block 2> /dev/null | grep '^ublkb' || true; } | sort -u > "${dir}/ublk"
    { ls -d /dev/loop[0-9]* 2> /dev/null | while read -r loop; do
        [ -e "/sys/block/$(basename "${loop}")/loop/backing_file" ] && echo "${loop}"
    done || true; } | sort -u > "${dir}/loops"
    find /sys/fs/cgroup -mindepth 1 -maxdepth 3 -type d 2> /dev/null | sort -u > "${dir}/cgroups" || true
    findmnt -rn -o TARGET 2> /dev/null | sort -u > "${dir}/mounts" || true
}
snapshot "${out}/host-before"

if [ "${load_modules}" -eq 1 ]; then
    for module in ublk_drv vsock_loopback erofs; do
        if sudo -n modprobe "${module}" 2> /dev/null; then
            line "NOTE loaded ${module}"
        else
            line "WARN could not load ${module}; its tests will skip"
        fi
    done
fi

# The tests' own names for the runtime profile's binaries.
[ -z "${AGENTRUN_FIRECRACKER:-}" ] || export AGENTRUN_FIRECRACKER_BINARY="${AGENTRUN_FIRECRACKER_BINARY:-${AGENTRUN_FIRECRACKER}}"
[ -z "${AGENTRUN_KERNEL:-}" ] || export AGENTRUN_FIRECRACKER_KERNEL="${AGENTRUN_FIRECRACKER_KERNEL:-${AGENTRUN_KERNEL}}"
[ -z "${AGENTRUN_CLOUD_HYPERVISOR:-}" ] || export AGENTRUN_CLOUD_HYPERVISOR_BINARY="${AGENTRUN_CLOUD_HYPERVISOR_BINARY:-${AGENTRUN_CLOUD_HYPERVISOR}}"
[ -z "${AGENTRUN_CLOUD_HYPERVISOR_KERNEL:-}" ] || export AGENTRUN_CLOUD_HYPERVISOR_KERNEL
if [ -z "${AGENTRUN_TEST_STATIC_BINARY:-}" ]; then
    busybox=${AGENTRUN_BUSYBOX:-$(command -v busybox 2> /dev/null || true)}
    if [ -n "${busybox}" ] && file -L "${busybox}" 2> /dev/null | grep -q 'statically linked'; then
        export AGENTRUN_TEST_STATIC_BINARY="${busybox}"
    fi
fi
for name in AGENTRUN_FIRECRACKER_BINARY AGENTRUN_FIRECRACKER_KERNEL AGENTRUN_CLOUD_HYPERVISOR_BINARY \
    AGENTRUN_CLOUD_HYPERVISOR_KERNEL AGENTRUN_TEST_STATIC_BINARY; do
    if [ -n "${!name:-}" ]; then
        line "NOTE ${name}=${!name}"
    else
        line "NOTE ${name} is unset: the tests that need it build their own or skip"
    fi
done

# The suites. privileged-tests.sh prints one line per suite at its end; each is a row here.
args=()
[ "${allow_skips}" -eq 0 ] || args+=(--allow-skips)
log="${out}/privileged.log"
status=0
(cd "${tree}" && scripts/privileged-tests.sh ${args[@]+"${args[@]}"}) > "${log}" 2>&1 || status=$?
rows=0
while IFS= read -r result; do
    rows=$((rows + 1))
    case "${result}" in
        "ok   "*)
            suite=${result#ok   }
            row "${suite%%:*}" ok "${suite#*: }"
            ;;
        "FAIL "*)
            suite=${result#FAIL }
            row "${suite%%:*}" FAIL "${suite#*: }"
            ;;
    esac
done < <(grep -E '^(ok   |FAIL )' "${log}" || true)
if [ "${rows}" -eq 0 ]; then
    row privileged-tests FAIL "no suite reported (exit ${status}): $(grep -v '^[[:space:]]*$' "${log}" | tail -1)"
elif [ "${status}" -ne 0 ] && [ "${failures}" -eq 0 ]; then
    row privileged-tests FAIL "exited ${status}: $(tail -1 "${log}")"
fi

# What the suites left behind: anything on the host after them that was not there before. Network
# namespaces, nft tables, ublk devices and loop devices are root's alone and fail the run; links,
# cgroups and mounts are noted only, because other tenants' containers and sessions make them
# all the time.
snapshot "${out}/host-after"
for kind in netns nft ublk loops links cgroups mounts; do
    left=$(comm -13 "${out}/host-before/${kind}" "${out}/host-after/${kind}" | head -20 | paste -sd ' ' -)
    if [ -z "${left}" ]; then
        row "left:${kind}" ok "nothing left behind"
    else
        case "${kind}" in
            netns | nft | ublk | loops) row "left:${kind}" FAIL "left behind: ${left}" ;;
            *) line "WARN new ${kind} since the suites started (maybe another tenant's): ${left}" ;;
        esac
    fi
done

if [ "${failures}" -gt 0 ]; then
    line "RESULT ${failures} suite(s) failed; report in ${out}"
    exit 1
fi
line "RESULT linux suites passed; report in ${out}"
exit 0
