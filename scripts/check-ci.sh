#!/usr/bin/env bash
# Checks a CI result: that a run of scripts/ci.sh (or the hosted workflow, with --github) passed
# every gate for exactly the tree in front of you.
#
# usage: scripts/check-ci.sh [--result DIR] [--tree DIR] [--commit SHA] [--require GATE,...]
#                            [--allow-skip GATE,...] [--allow-dirty] [--any-os]
#                            [--max-age-hours N] [--github] [--workflow FILE]
#
#   --result DIR        a result directory of ci.sh (default: the newest under <tree>/target/ci)
#   --tree DIR          the checkout the result must be of (default: the one holding this script)
#   --commit SHA        the commit the result must name (default: the tree's HEAD)
#   --require LIST      gates that must have passed: a SKIP of one fails even where
#                       --allow-skip names it
#   --allow-skip LIST   gates whose SKIP (a run's --skip) is accepted; no other SKIP is
#   --allow-dirty       accept a run of a tree that differed from its commit, provided the tree
#                       holds today exactly what it held then
#   --any-os            accept a run on another system than Linux (where the Linux-gated tests
#                       are not even compiled)
#   --max-age-hours N   refuse a result that ended more than N hours ago
#   --github            check the hosted workflow's runs of the commit too (needs gh)
#   --workflow FILE     the hosted workflow (default ci.yml)
#
# Each check prints a PASS or FAIL line; the last line is the RESULT. Exit 0 when the result
# holds, 1 when any check fails, 2 on a usage error or when there is no result to read.
set -euo pipefail
export LC_ALL=C

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=ci-lib.sh
. "${here}/ci-lib.sh"

usage() {
    sed -n '/^# usage:/,/^#   --workflow/{s/^# \{0,1\}//;p;}' "$0" >&2
    exit 2
}

result=
tree="${CI_ROOT}"
commit=
require=
allow_skip=
allow_dirty=0
any_os=0
max_age=
github=0
workflow=ci.yml
while [ $# -gt 0 ]; do
    case "$1" in
        --result) [ $# -ge 2 ] || usage; result=$2; shift 2 ;;
        --tree) [ $# -ge 2 ] || usage; tree=$2; shift 2 ;;
        --commit) [ $# -ge 2 ] || usage; commit=$2; shift 2 ;;
        --require) [ $# -ge 2 ] || usage; require=$2; shift 2 ;;
        --allow-skip) [ $# -ge 2 ] || usage; allow_skip=$2; shift 2 ;;
        --allow-dirty) allow_dirty=1; shift ;;
        --any-os) any_os=1; shift ;;
        --max-age-hours) [ $# -ge 2 ] || usage; max_age=$2; shift 2 ;;
        --github) github=1; shift ;;
        --workflow) [ $# -ge 2 ] || usage; workflow=$2; shift 2 ;;
        -h | --help) usage ;;
        *) echo "check-ci.sh: unknown argument: $1" >&2; usage ;;
    esac
done
if [ -n "${max_age}" ] && ! [[ "${max_age}" =~ ^[0-9]+$ ]]; then
    ci_die "--max-age-hours takes a whole number of hours"
fi
[ -d "${tree}" ] || ci_die "--tree ${tree} is not a directory"
tree=$(cd "${tree}" && pwd)
[ -n "${commit}" ] || commit=$(ci_commit "${tree}")

if [ -z "${result}" ]; then
    # The newest run that finished: one whose ci.json was written.
    result=$(ls -1dt "${tree}"/target/ci/*/ 2>/dev/null | while read -r dir; do
        [ -f "${dir}ci.json" ] && { echo "${dir%/}"; break; }
    done || true)
    [ -n "${result}" ] || ci_die "no CI result under ${tree}/target/ci; run scripts/ci.sh first or name one with --result"
fi
[ -f "${result}/ci.json" ] || ci_die "${result} holds no ci.json: the run did not finish"
json="${result}/ci.json"
python3 -I -c 'import json, sys; json.load(open(sys.argv[1]))' "${json}" 2>/dev/null ||
    ci_die "${json} does not parse as JSON"

failures=0
pass() { printf 'PASS %s\n' "$*"; }
fail() {
    printf 'FAIL %s\n' "$*"
    failures=$((failures + 1))
}

# The library ci.sh records its gates with fails a gate it cannot run yet: a gate planted here as
# not yet ported must be a FAIL that names it, and must fail the run's result. Otherwise no FAIL
# below would mean what it says.
planted() {
    local scratch
    scratch=$(mktemp -d)
    (
        ci_out_init "${scratch}" > /dev/null
        ci_unported planted "nothing runs it" > /dev/null
        if ci_result gate > /dev/null; then
            echo "a run with a gate not yet ported passed"
        elif ! grep -qx "planted	FAIL	0	$(ci_log_name planted)" "${CI_TSV}"; then
            echo "the gate not yet ported is no FAIL in the run's table"
        elif ! grep -qx "not yet ported: planted: nothing runs it" "${CI_OUT}/$(ci_log_name planted)"; then
            echo "the gate not yet ported does not say so in its log"
        elif ! grep -q "(not yet ported: planted)" "${CI_SUMMARY}"; then
            echo "the run's RESULT does not name the gate not yet ported"
        fi
    ) 2>&1
    rm -rf "${scratch}"
}
if planted_wrong=$(planted) && [ -z "${planted_wrong}" ]; then
    pass "a gate not yet ported fails the run and is named by it"
else
    fail "the CI library lets a gate not yet ported through: ${planted_wrong:-it did not run}"
fi
in_list() { # <name> <comma list>
    local item
    IFS=, read -r -a items <<<"$2"
    for item in "${items[@]}"; do
        [ "${item}" = "$1" ] && return 0
    done
    return 1
}
get() { ci_json_get "${json}" "$@"; }

# The commit, and the state of the tree.
recorded=$(get commit)
if [ "${recorded}" = "${commit}" ]; then
    pass "the result is of commit ${commit}"
else
    fail "the result is of commit ${recorded}, not ${commit}"
fi
dirty=$(get dirty_paths)
if [ "${dirty}" = 0 ]; then
    pass "the run's tree was its commit, with nothing changed"
elif [ "${allow_dirty}" -eq 1 ]; then
    now=$(ci_tree_digest "${tree}")
    if [ "$(get tree_sha256)" = "${now}" ]; then
        pass "the run's tree differed from its commit in ${dirty} path(s), and the tree holds the same today"
    else
        fail "the run's tree differed from its commit in ${dirty} path(s), and the tree has changed since"
    fi
else
    fail "the run's tree differed from its commit in ${dirty} path(s) (--allow-dirty to accept the same state)"
fi
if [ "$(ci_dirty "${tree}")" != 0 ] && [ "${allow_dirty}" -eq 0 ]; then
    fail "${tree} differs from its commit today, so no result can be of it"
fi

# The host and the priority the run started at.
os=$(get os)
if [ "${os}" = Linux ] || [ "${any_os}" -eq 1 ]; then
    pass "the run was on ${os} ($(get arch), kernel $(get kernel))"
else
    fail "the run was on ${os}: the Linux-gated tests were not even compiled (--any-os to accept)"
fi
policy=$(get priority policy)
nice=$(get priority nice)
if { [ "${policy}" = TS ] || [ "${policy}" = "-" ]; } && [ "${nice}" = 0 ]; then
    pass "the run started at the scheduler's default priority"
else
    fail "the run started at policy ${policy}, nice ${nice}: the priority test measured nothing"
fi
started=$(get started_ms)
ended=$(get ended_ms)
if [ "${ended}" -ge "${started}" ]; then
    pass "the run took $(((ended - started) / 1000)) s"
else
    fail "the run ended (${ended}) before it started (${started})"
fi
if [ -n "${max_age}" ]; then
    age_h=$((($(ci_now_ms) - ended) / 3600000))
    if [ "${age_h}" -le "${max_age}" ]; then
        pass "the result is ${age_h} h old"
    else
        fail "the result is ${age_h} h old, past ${max_age} h"
    fi
fi

# Every gate the tree has today: each must have run and passed, or be a skip accepted here. A gate
# the tree cannot run yet failed in the run and fails here: nothing is accepted in its place.
mapfile -t expected < <(ci_gates "${tree}")
declare -A status_of=()
while IFS=$'\t' read -r name status _secs log; do
    status_of["${name}"]="${status}"
    if [ "${status}" != SKIP ] && [ ! -f "${result}/${log}" ]; then
        fail "${name}: its log ${log} is not in the result"
    fi
done < <(python3 -I - "${json}" <<'PY'
import json, sys
for gate in json.load(open(sys.argv[1], encoding="utf-8"))["gates"]:
    print(f'{gate["name"]}\t{gate["status"]}\t{gate["seconds"]}\t{gate["log"]}')
PY
)
for gate in "${expected[@]}"; do
    status=${status_of["${gate}"]:-}
    case "${status}" in
        ok) pass "${gate}" ;;
        FAIL)
            if why=$(ci_unported_why "${gate}"); then
                fail "not yet ported: ${gate}: ${why}"
            else
                fail "${gate} failed; see ${result}/$(ci_log_name "${gate}")"
            fi
            ;;
        SKIP)
            if in_list "${gate}" "${require}"; then
                fail "${gate} was skipped, and --require names it"
            elif in_list "${gate}" "${allow_skip}"; then
                pass "${gate} skipped (accepted)"
            else
                fail "${gate} was skipped; it must run (or name it with --allow-skip)"
            fi
            ;;
        "") fail "${gate} never ran: the result predates it or the run left it out with --only" ;;
        *) fail "${gate} has the status ${status}" ;;
    esac
done
for name in "${!status_of[@]}"; do
    known=0
    for gate in "${expected[@]}"; do
        [ "${gate}" = "${name}" ] && known=1
    done
    [ "${known}" -eq 1 ] || printf 'NOTE %s ran but is not a gate of this tree today\n' "${name}"
done

# The hosted workflow's runs of the commit.
if [ "${github}" -eq 1 ]; then
    if ! command -v gh > /dev/null 2>&1; then
        fail "--github needs gh, which is not installed"
    else
        runs=$(cd "${tree}" && gh run list --commit "${commit}" --workflow "${workflow}" \
            --json status,conclusion,url,databaseId --limit 20 2>&1) || runs=
        verdict=$(printf '%s' "${runs}" | python3 -I -c '
import json, sys
try:
    runs = json.load(sys.stdin)
except ValueError:
    print("unreadable"); sys.exit()
done = [r for r in runs if r.get("status") == "completed"]
good = [r for r in done if r.get("conclusion") == "success"]
if good:
    print("success " + good[0].get("url", ""))
elif done:
    print("failed " + done[0].get("conclusion", "") + " " + done[0].get("url", ""))
elif runs:
    print("pending " + runs[0].get("url", ""))
else:
    print("none")
')
        case "${verdict}" in
            success*) pass "the hosted workflow ${workflow} passed for ${commit}: ${verdict#success }" ;;
            failed*) fail "the hosted workflow ${workflow} did not pass for ${commit}: ${verdict#failed }" ;;
            pending*) fail "the hosted workflow ${workflow} has not finished for ${commit}: ${verdict#pending }" ;;
            none) fail "the hosted workflow ${workflow} has no run of ${commit}" ;;
            *) fail "gh did not answer with the workflow's runs" ;;
        esac
    fi
fi

if [ "${failures}" -gt 0 ]; then
    echo "RESULT ${failures} check(s) failed; result in ${result}"
    exit 1
fi
echo "RESULT the CI result of ${commit} holds; result in ${result}"
exit 0
