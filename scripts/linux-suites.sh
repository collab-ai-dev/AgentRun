#!/usr/bin/env bash
# The privileged Linux suites of one tree, run last and alone: every test that needs root or a
# kernel feature (scripts/privileged-tests.sh: ublk, userfaultfd, nf_tables and network
# namespaces, cgroup v2, the VMM binaries, EROFS mounts, the host probes, then the engine's tests
# on ext4, XFS and btrfs), then the named suites (native network, native admission, guest network
# init, remote-block, remote-device, the pager, the allocator and the rest, one row each, so the
# report compares suite by suite with the reference's; a named suite without a test here counts as
# unported where scripts/unported-steps.tsv lists it with its issue, and fails where it does not), and
# then a check that they left the host as they found it.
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
# AGENTRUN_CLOUD_HYPERVISOR becomes AGENTRUN_CLOUD_HYPERVISOR_BINARY, and a static busybox with a
# `sleep` (AGENTRUN_BUSYBOX where it has one, else the host's) becomes AGENTRUN_TEST_STATIC_BINARY.
#
# Report: suites.tsv (suite, ok/UNPORTED/FAIL, detail), privileged.log, host-before/ and host-after/,
# and summary.txt whose last line is the RESULT. Exit 0 when no suite failed and nothing was left
# behind (in a strict run, ACC_STRICT=1, none is unported either), 1 otherwise, 2 on a usage error or
# a host that cannot run them.
set -euo pipefail
export LC_ALL=C

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# The list of what has no test here yet, and the issue of each.
# shellcheck source=drill-verdict.sh
source "${here}/drill-verdict.sh"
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
passes=0
unported=0

line() { printf '%s %s\n' "$(printf '%(%H:%M:%S)T' -1)" "$*" | tee -a "${summary}"; }
row() { # <suite> <ok|UNPORTED|FAIL> <detail>
    printf '%s\t%s\t%s\n' "$1" "$2" "$3" >> "${table}"
    case "$2" in
        ok) line "PASS $1: $3"; passes=$((passes + 1)) ;;
        UNPORTED) line "UNPORTED $1: $3"; unported=$((unported + 1)) ;;
        *) line "FAIL $1: $3"; failures=$((failures + 1)) ;;
    esac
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

# The flows of the host's own table that carry an admission's mark, the top bit set, from the
# listing of conntrack(8) on stdin: "<protocol> zone=<zone> mark=<mark>" each. A node's hub has its
# own table, which goes with its namespace; the worker's onward flows are in the host's.
marked_flows() {
    awk '{
        mark = ""; zone = "zone=0"
        for (i = 1; i <= NF; i++) {
            if ($i ~ /^mark=/) mark = substr($i, 6)
            if ($i ~ /^zone=/) zone = $i
        }
        if (mark + 0 >= 2147483648) print $1, zone, "mark=" mark
    }' | sort -u
}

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
    { ip rule show && ip -6 rule show; } 2> /dev/null | sort -u > "${dir}/rules" || true
    { ip route show table all && ip -6 route show table all; } 2> /dev/null \
        | sed -E 's/ (expires|hoplimit|pref) [^ ]+//g; s/[[:space:]]+$//' | sort -u > "${dir}/routes" || true
    ip neigh show nud permanent 2> /dev/null | sort -u > "${dir}/neighbours" || true
    { [ -z "${conntrack}" ] || sudo -n "${conntrack}" -L 2> /dev/null | marked_flows; } > "${dir}/flows" || true
}
conntrack=$(PATH="${PATH}:/usr/sbin:/sbin" command -v conntrack || true)
[ -n "${conntrack}" ] || line "NOTE no conntrack(8) here: the flows that the suites leave are not compared"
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
    # The spawn tests run it as `sleep` in a VMM's place. The profile's busybox is the tools drive's,
    # which may hold the applets the guest's init runs and no other.
    for busybox in "${AGENTRUN_BUSYBOX:-}" "$(command -v busybox 2> /dev/null || true)"; do
        if [ -n "${busybox}" ] && file -L "${busybox}" 2> /dev/null | grep -q 'statically linked' \
            && (exec -a sleep "${busybox}" 0) > /dev/null 2>&1; then
            export AGENTRUN_TEST_STATIC_BINARY="${busybox}"
            break
        fi
    done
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

# The named suites, a row each, so the report compares suite by suite with the reference's run of
# the same table: "<name>|<cargo test targets>|<libtest arguments>", or "<name>|-|<what is
# missing>" for a suite without a test here, which scripts/unported-steps.tsv lists. A suite whose
# targets are one of the privileged suites above takes that suite's verdict; every other runs here
# with its ignored tests included, built as the calling user and run as root.
named_suites=(
    "native network|-p agentrun-net --test kernel|--test-threads 4"
    "native network start|-p agentrun-net --test hub_start|--test-threads 4"
    "native direct routes|-p agentrun-net --test direct|--test-threads 4"
    "native admission|-p agentrun-egress --test interception|--test-threads 2"
    "native flow transfer|-p agentrun-daemon --test connections a_live_update|--test-threads 1"
    "guest network init|-p agentrun-linux-agent --lib net::|--test-threads 1"
    "guest file transfers|-p agentrun-agent-core --test transfers|--test-threads 1"
    "agentrund lib|-p agentrun-node -p agentrun-daemon --lib|--test-threads 32"
    "remote-block|-p agentrun-layer-codec|--test-threads 32"
    "remote-device|-p agentrun-ublk|--test-threads 1"
    "remote lib|-p agentrun-remote --lib|--test-threads 8"
    "remote-memory lib|-p agentrun-pager --lib|--test-threads 32"
    "remote-memory pager|-p agentrun-pager --test paging|--test-threads 8"
    "artifact-range|-p agentrun-remote-reads|--test-threads 32"
    "node pager|-|the remote process opens no userfaultfd memory backing (the pager is built and off; a memory backing needs a memory device), so no backing is armed for the VMM it names"
    "pager takeover|-|with no userfaultfd memory backing, no replacement remote process takes a guest's fault descriptor over from its VMM"
    "memory device|-p agentrun-daemon --test remote_reads restore|a_memory_device --test-threads 1"
    "rootfs backing|-p agentrun-remote --test restart|--test-threads 4"
    "publication|-p agentrun-publication --test publish|--test-threads 4"
    "fill|-p agentrun-daemon --test remote_reads the_node_stores_fills_and_flattens_through_the_remote_process|--test-threads 4"
    "cross-node create|-|no suite starts a sandbox over a remote root on a real kernel; the acceptance scenarios of a cold restore do, with guests"
    "allocator|-p agentrun-allocator --lib|--test-threads 1"
)
# The privileged suites' verdicts, by "<package>|<target>|<filter>".
declare -A privileged=()
while IFS=$'\t' read -r name verdict detail; do
    case "${name}" in *"|"*) privileged["${name}"]="${verdict}	${detail}" ;; esac
done < "${table}"
host_triple=$(rustc -vV 2> /dev/null | sed -n 's/^host: //p')
[ -n "${host_triple}" ] || suites_die "cannot read the host triple from rustc"
runner_words=("\"sudo\"" "\"-n\"" "\"/usr/bin/env\"")
while IFS= read -r name; do
    value="${!name}"
    value="${value//\\/\\\\}"
    value="${value//\"/\\\"}"
    runner_words+=("\"${name}=${value}\"")
done < <(compgen -e | grep -E '^(AGENTRUN_|RUST_BACKTRACE$|RUST_LOG$|TMPDIR$)' || true)
runner="target.${host_triple}.runner=[$(IFS=,; echo "${runner_words[*]}")]"
for suite in "${named_suites[@]}"; do
    IFS='|' read -r name targets extra <<< "${suite}"
    if acc_ported "${name}"; then
        if [ "${targets}" = - ]; then
            row "${name}" FAIL "it has no test, and scripts/unported-steps.tsv does not list it: ${extra}"
            continue
        fi
    elif [ "${targets}" = - ]; then
        row "${name}" UNPORTED "${extra} (issue ${ACC_ISSUE})"
        continue
    else
        row "${name}" FAIL "it has a test, but scripts/unported-steps.tsv lists it (issue ${ACC_ISSUE}): remove its line"
        continue
    fi
    read -r -a words <<< "${targets}"
    # One package and one test target the privileged suites ran: their verdict.
    if [ "${#words[@]}" -eq 4 ] && [ "${words[0]}" = -p ] && [ "${words[2]}" = --test ]; then
        known="${privileged["${words[1]}|--test ${words[3]}|"]:-}"
        if [ -n "${known}" ]; then
            row "${name}" "${known%%	*}" "as the privileged suite ${words[1]} --test ${words[3]}: ${known#*	}"
            continue
        fi
    fi
    suite_log="${out}/suite-${name// /-}.log"
    line "running ${name}: cargo test ${targets} -- --include-ignored ${extra}"
    suite_status=0
    # shellcheck disable=SC2086
    (cd "${tree}" && cargo test --locked --config "${runner}" ${targets} -- --include-ignored --nocapture ${extra}) \
        > "${suite_log}" 2>&1 || suite_status=$?
    # Every `test result:` line, because one invocation can produce several binaries and a suite
    # passes only if all of them do.
    passed=$(sed -n 's/^test result: ok\. \([0-9]*\) passed.*/\1/p' "${suite_log}" | awk '{s += $1} END {print s + 0}')
    failed_results=$(grep -c '^test result: FAILED' "${suite_log}" || true)
    skips=$(grep -c 'skipped:' "${suite_log}" || true)
    if [ "${suite_status}" -ne 0 ] || [ "${failed_results}" -gt 0 ]; then
        row "${name}" FAIL "exit ${suite_status}: $(grep -v '^[[:space:]]*$' "${suite_log}" | tail -1 | cut -c1-200)"
    elif [ "${passed}" -eq 0 ]; then
        row "${name}" FAIL "no test ran"
    elif [ "${skips}" -gt 0 ] && [ "${allow_skips}" -eq 0 ]; then
        row "${name}" FAIL "${skips} skipped (${passed} passed)"
    else
        row "${name}" ok "${passed} passed, ${skips} skipped"
    fi
done

# What the suites left behind: anything on the host after them that was not there before. Network
# namespaces, nft tables, ublk devices, loop devices, routing rules, permanent neighbours and flows
# of an admission are root's alone and fail the run; links, routes, cgroups and mounts are noted
# only, because other tenants' containers and sessions make them all the time.
snapshot "${out}/host-after"
for kind in netns nft ublk loops rules neighbours flows links routes cgroups mounts; do
    left=$(comm -13 "${out}/host-before/${kind}" "${out}/host-after/${kind}" | head -20 | paste -sd '|' - | sed 's/|/ | /g')
    if [ -z "${left}" ]; then
        row "left:${kind}" ok "nothing left behind"
    else
        case "${kind}" in
            netns | nft | ublk | loops | rules | neighbours | flows) row "left:${kind}" FAIL "left behind: ${left}" ;;
            *) line "WARN new ${kind} since the suites started (maybe another tenant's): ${left}" ;;
        esac
    fi
done

counts="${passes} passed, ${failures} failed, ${unported} unported, 0 skipped"
word=passed status=0
if [ "${failures}" -gt 0 ] || { [ "${ACC_STRICT}" != 0 ] && [ "${unported}" -gt 0 ]; }; then
    word=failed status=1
fi
line "RESULT ${word}: ${counts}; linux suites; report in ${out}"
exit "${status}"
