#!/usr/bin/env bash
# The workspace gates of one tree, each run apart and each recorded, so one failure hides none of
# the others: every gate of scripts/verify.py as its own step, the derived state's tests against a
# Redis server of the run's own on loopback, clippy of the crates built for other targets (the
# Windows guest's for x86_64-pc-windows-gnu, the browser desktop's for wasm32-unknown-unknown),
# then the gates this tree cannot run yet, each failing by name.
#
# usage: scripts/ci.sh [--tree DIR] [--out DIR] [--only GATE,...] [--skip GATE,...]
#                      [--with GATE,...] [--jobs N] [--list]
#
#   --tree DIR     the checkout whose gates run (default: the one holding this script)
#   --out DIR      the result directory (default <tree>/target/ci/<UTC date-time>)
#   --only LIST    run only these gates (names as --list prints them)
#   --skip LIST    leave these gates out; each prints a SKIP line, the one way to leave a gate
#                  out without failing the run
#   --with LIST    also run these gates, which a run leaves out by default: verify:upstream-tests,
#                  which builds the VMMs' own tests and makes TAP devices. Left out and not named
#                  by --skip, it fails the run as not run
#   --jobs N       cargo's build jobs (CARGO_BUILD_JOBS)
#   --list         print the gates in order and exit
#
# The run must start at the scheduler's own priority (SCHED_OTHER, nice 0): a test of the
# workspace asserts the priority its threads take relative to the one it starts at, which must be
# the default. Started otherwise, the run refuses before any gate (exit 2).
#
# Nothing here touches the host's network: a runner may run it beside drills that hold native
# planes. The privileged suites, which make and tear down network state, are linux-suites.sh's.
#
# The run fails closed: a gate that cannot run on this host (no redis, no postgres, a target or
# tool not installed) fails unless --skip names it, and so does a gate left out by default.
#
# The result directory is read by scripts/check-ci.sh. Exit 0 when every gate passed or was named
# by --skip, 1 when any failed, 2 on a usage error or a refused start.
set -euo pipefail
export LC_ALL=C

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=ci-lib.sh
. "${here}/ci-lib.sh"

usage() {
    sed -n '/^# usage:/,/^#   --list/{s/^# \{0,1\}//;p;}' "$0" >&2
    exit 2
}

tree="${CI_ROOT}"
out=
only=
skip=
with=
jobs=
list=0
while [ $# -gt 0 ]; do
    case "$1" in
        --tree) [ $# -ge 2 ] || usage; tree=$2; shift 2 ;;
        --out) [ $# -ge 2 ] || usage; out=$2; shift 2 ;;
        --only) [ $# -ge 2 ] || usage; only=$2; shift 2 ;;
        --skip) [ $# -ge 2 ] || usage; skip=$2; shift 2 ;;
        --with) [ $# -ge 2 ] || usage; with=$2; shift 2 ;;
        --jobs) [ $# -ge 2 ] || usage; jobs=$2; shift 2 ;;
        --list) list=1; shift ;;
        -h | --help) usage ;;
        *) echo "ci.sh: unknown argument: $1" >&2; usage ;;
    esac
done

[ -d "${tree}" ] || ci_die "--tree ${tree} is not a directory"
tree=$(cd "${tree}" && pwd)
[ -f "${tree}/scripts/verify.py" ] || ci_die "${tree} has no scripts/verify.py"
if [ -n "${jobs}" ]; then
    [[ "${jobs}" =~ ^[1-9][0-9]*$ ]] || ci_die "--jobs takes a positive number"
    export CARGO_BUILD_JOBS="${jobs}"
fi

# The gates, in order: verify's own, each as verify:<gate>, the derived state's Redis suite, the
# other targets' clippy, then the gates this tree cannot run yet.
mapfile -t gates < <(ci_gates "${tree}")
[ "${#gates[@]}" -gt 1 ] && [[ "${gates[0]}" == verify:* ]] || ci_die "scripts/verify.py --list named no gate"

if [ "${list}" -eq 1 ]; then
    printf '%s\n' "${gates[@]}"
    exit 0
fi

in_list() { # <name> <comma list>
    local item
    IFS=, read -r -a items <<<"$2"
    for item in "${items[@]}"; do
        [ "${item}" = "$1" ] && return 0
    done
    return 1
}

# Every name given must be a gate: a misspelt --skip would otherwise run what it meant to leave.
for given in ${only//,/ } ${skip//,/ } ${with//,/ }; do
    known=0
    for gate in "${gates[@]}"; do
        [ "${gate}" = "${given}" ] && known=1
    done
    [ "${known}" -eq 1 ] || ci_die "${given} is not a gate (see --list)"
done

# Left out unless asked for: the upstream tests, whose VMM test suites make TAP devices on the host
# (host network state; that is the privileged suites' part). Left out, it fails the run unless
# --skip names it.
default_out() {
    [ "$1" = verify:upstream-tests ]
}

problem=$(ci_priority_problem)
if [ -n "${problem}" ]; then
    ci_die "${problem}: start ci.sh at the scheduler's default priority (SCHED_OTHER, nice 0)"
fi

if [ -z "${out}" ]; then
    stamp=$(TZ=UTC0 printf '%(%Y%m%dT%H%M%SZ)T' -1)
    out="${tree}/target/ci/${stamp}"
fi
ci_out_init "${out}"
ci_line "ci of ${tree} at $(ci_commit "${tree}") ($(ci_dirty "${tree}") path(s) differ from it); priority $(ci_priority)"

run_verify_gate() { # <gate>
    (cd "${tree}" && python3 scripts/verify.py --only "$1")
}

# The derived state's tests against a Redis server of their own, on a free loopback port; a test
# that reports it did not run fails the gate.
run_derived_redis() {
    local port pidfile log status=0
    port=$(python3 -I -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()')
    pidfile="${CI_OUT}/redis.pid"
    redis-server --port "${port}" --bind 127.0.0.1 --save "" --appendonly no --daemonize yes \
        --pidfile "${pidfile}" --dir "${CI_OUT}" --logfile "${CI_OUT}/redis-server.log" || return 1
    local waited=0
    until redis-cli -p "${port}" ping 2>/dev/null | grep -q PONG; do
        waited=$((waited + 1))
        if [ "${waited}" -gt 50 ]; then
            echo "redis-server did not answer on 127.0.0.1:${port}"
            status=1
            break
        fi
        sleep 0.2
    done
    log="${CI_OUT}/derived-redis.cargo.log"
    if [ "${status}" -eq 0 ]; then
        (cd "${tree}" && AGENTRUN_TEST_REDIS_URL="redis://127.0.0.1:${port}" \
            cargo test --locked -p agentrun-cp-derived --all-features -- --nocapture) > "${log}" 2>&1 || status=$?
        # A simulated run asks the same of a Redis as of the backend in memory.
        (cd "${tree}" && AGENTRUN_TEST_REDIS_URL="redis://127.0.0.1:${port}" \
            cargo test --locked -p agentrun-cp-sim --lib derived:: -- --nocapture) >> "${log}" 2>&1 || status=$?
        cat "${log}"
        if grep -F "not run:" "${log}"; then
            echo "a test of the derived state did not run against the server"
            status=1
        fi
    fi
    if [ -s "${pidfile}" ]; then
        kill "$(cat "${pidfile}")" 2>/dev/null || true
    fi
    return "${status}"
}

# clippy of the crates a target builds, with every warning an error.
run_target_clippy() { # <target> <package>...
    local target=$1
    shift
    local -a packages=()
    local package
    for package in "$@"; do
        packages+=(-p "${package}")
    done
    (cd "${tree}" && cargo clippy --locked "${packages[@]}" --all-targets --target "${target}" -- -D warnings)
}

# target_missing <target>: why the host cannot build for the target; nothing when it can.
target_missing() {
    command -v cargo > /dev/null 2>&1 || { echo "cargo is not on PATH"; return; }
    if command -v rustup > /dev/null 2>&1; then
        (cd "${tree}" && rustup target list --installed 2>/dev/null) | grep -qx "$1" \
            || echo "the toolchain has no $1 target installed (rustup target add $1)"
    fi
}

for gate in "${gates[@]}"; do
    if [ -n "${only}" ] && ! in_list "${gate}" "${only}"; then
        continue
    fi
    if [ -n "${skip}" ] && in_list "${gate}" "${skip}"; then
        ci_skip "${gate}" "left out by --skip"
        continue
    fi
    if default_out "${gate}" && ! in_list "${gate}" "${with}" && ! in_list "${gate}" "${only}"; then
        ci_not_run "${gate}" "left out unless named with --with"
        continue
    fi
    case "${gate}" in
        verify:*)
            ci_step "${gate}" run_verify_gate "${gate#verify:}"
            ;;
        derived-redis)
            if ! command -v redis-server > /dev/null 2>&1 || ! command -v redis-cli > /dev/null 2>&1; then
                ci_not_run "${gate}" "redis-server and redis-cli are not both installed"
            elif ! command -v cargo > /dev/null 2>&1; then
                ci_not_run "${gate}" "cargo is not on PATH"
            else
                ci_step "${gate}" run_derived_redis
            fi
            ;;
        clippy:*)
            missing=$(target_missing "${gate#clippy:}")
            if [ -n "${missing}" ]; then
                ci_not_run "${gate}" "${missing}"
            else
                mapfile -t target_packages < <(ci_target_packages "${gate#clippy:}")
                ci_step "${gate}" run_target_clippy "${gate#clippy:}" "${target_packages[@]}"
            fi
            ;;
        *)
            ci_unported "${gate}" "$(ci_unported_why "${gate}")"
            ;;
    esac
done

ci_json_write "${tree}"
if ci_result gate; then
    exit 0
fi
exit 1
