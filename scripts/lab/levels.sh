#!/usr/bin/env bash
# The node lifecycle levels against a node already running on this host with its production
# configuration: the same runs and the same flags as the source bench's authoritative single-node
# acceptance, so their numbers compare like for like.
#
# Every run passes --require-authoritative: the bench refuses simulated, non-Linux, nested and
# debug evidence. The four levels each assert their own served_from: template (a boot), snapshot
# (a restore of the template's startup snapshot), warm (a take of stock the bench builds on the
# node itself) and exec (the exec round trip of a running guest), each to <level>.json.
#
# The lab's acceptance runner builds agentrund debug; check which build the running node is
# before putting its numbers beside a reference's --release ones.
#
# Environment, defaults in brackets:
#   AGENTRUN_ADMIN_TOKEN_FILE, AGENTRUN_TENANT_TOKEN_FILE, AGENTRUN_CONTROL_TOKEN_FILE  [required]
#   AGENTRUN_TEMPLATE [acceptance]         a template the node holds
#   AGENTRUN_ENDPOINT [http://127.0.0.1:2666]
#   AGENTRUN_SAMPLES [30]; AGENTRUN_EXEC_SAMPLES [AGENTRUN_SAMPLES]; AGENTRUN_POOL_SIZE [4]
#   AGENTRUN_BASELINES [crates/tools/bench/baselines]  judged against when it exists
#   AGENTRUN_EXCLUSIVE_HOST=1              nothing else uses the host: the baseline decides
#   AGENTRUN_COMMIT                        the commit under test, named in each report
#   AGENTRUN_BURST_CONCURRENCY [AGENTRUN_BURST_SAMPLES=256]   adds burst.json
#   AGENTRUN_DENSITY_BATCH [AGENTRUN_DENSITY_SAMPLES=3, AGENTRUN_DENSITY_SETTLE_SECS=20]
#                                          adds density.json
#   AGENTRUN_ACCEPTANCE_DIR [a temp directory]   the reports
set -euo pipefail

die() { echo "levels.sh: $*" >&2; exit 2; }

[ "$(uname -s)" = Linux ] || die "the levels run against a Linux node"

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
for var in AGENTRUN_ADMIN_TOKEN_FILE AGENTRUN_TENANT_TOKEN_FILE AGENTRUN_CONTROL_TOKEN_FILE; do
  [ -n "${!var:-}" ] || die "$var is required: the warm level builds and takes stock through the node-control routes"
  [ -r "${!var}" ] || die "$var: ${!var} does not read"
done

template=${AGENTRUN_TEMPLATE:-acceptance}
endpoint=${AGENTRUN_ENDPOINT:-http://127.0.0.1:2666}
samples=${AGENTRUN_SAMPLES:-30}
# The exec level takes its samples in one sandbox, so many cost no boot or restore; a tail
# percentile needs them.
exec_samples=${AGENTRUN_EXEC_SAMPLES:-$samples}
pool_size=${AGENTRUN_POOL_SIZE:-4}
baselines=${AGENTRUN_BASELINES:-$root/crates/tools/bench/baselines}
out=${AGENTRUN_ACCEPTANCE_DIR:-$(mktemp -d -t agentrun-levels.XXXXXX)}
mkdir -p "$out"

(cd "$root" && cargo build --release -p agentrun-bench --bin agentrun-bench)
bench=$root/target/release/agentrun-bench

common=(
  --endpoint "$endpoint"
  --token-file "$AGENTRUN_TENANT_TOKEN_FILE"
  --admin-token-file "$AGENTRUN_ADMIN_TOKEN_FILE"
  --control-token-file "$AGENTRUN_CONTROL_TOKEN_FILE"
  --template "$template"
  --pool-size "$pool_size"
  --require-authoritative
)
[ "${AGENTRUN_EXCLUSIVE_HOST:-0}" = 1 ] && common+=(--exclusive-host)
[ -n "${AGENTRUN_COMMIT:-}" ] && common+=(--commit "$AGENTRUN_COMMIT")

failed=0
# run <name> <bench flags...>: one level to <name>.json; a baseline file of the level judges it
# where one exists, and decides the run only on an exclusive host.
run() {
  local name=$1
  shift
  local judge=()
  if [ -f "$baselines/$name.json" ]; then
    judge=(--baselines "$baselines/$name.json")
  fi
  echo "== $name"
  local code=0
  "$bench" "${common[@]}" "$@" "${judge[@]}" --output "$out/$name.json" || code=$?
  case $code in
    0) ;;
    1)
      if [ "${AGENTRUN_EXCLUSIVE_HOST:-0}" = 1 ]; then
        echo "levels.sh: $name regressed past its baseline" >&2
        failed=1
      else
        echo "levels.sh: $name is past its baseline (advisory: the host was not attested exclusive)" >&2
      fi
      ;;
    *)
      echo "levels.sh: $name failed ($code)" >&2
      failed=1
      ;;
  esac
}

run template --level template --samples "$samples"
run snapshot --level snapshot --samples "$samples"
run warm --level warm --samples "$samples"
run exec --level exec --samples "$exec_samples"

if [ -n "${AGENTRUN_BURST_CONCURRENCY:-}" ]; then
  run burst --level snapshot --samples "${AGENTRUN_BURST_SAMPLES:-256}" \
    --concurrency "$AGENTRUN_BURST_CONCURRENCY"
fi
if [ -n "${AGENTRUN_DENSITY_BATCH:-}" ]; then
  run density --level density --vcpus 2 --mem-mib 2048 \
    --batch-size "$AGENTRUN_DENSITY_BATCH" \
    --samples "${AGENTRUN_DENSITY_SAMPLES:-3}" \
    --density-settle-secs "${AGENTRUN_DENSITY_SETTLE_SECS:-20}"
fi

echo "levels.sh: reports in $out"
exit "$failed"
