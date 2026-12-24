#!/usr/bin/env bash
# The sentry's final regression in one command: check the host, build the tree under test (or take
# its builds as files) and the reference, boot each sentry build once, make the native baselines and
# reference runs the work directory lacks, run every part, and run the gate. The exit status is the
# gate's: 0 every part passes, 1 a part fails or is missing, 2 a usage error. The driver itself
# exits 1 when the host check, a build, a smoke boot or gVisor's native baseline fails, or a run
# again finds other builds; 2 on bad arguments or a work directory that another run holds.
#
# The order: gVisor's tests alone (the native baseline where lacking, the part, the reference's run
# where lacking), then the lock-order run alone, then side by side, one second apart and at most
# MAX_GUESTS at once: each runtime's native baseline, test run and reference run, then census,
# census-fuzz, census-one-user, agent-drills and census-soak. Then the gate over every part.
#
# The work directory holds runs/<label>/ (the run: its log, inputs.txt, the copies of the tree and
# of the scripts, the builds, a report directory per part, gate.txt), baselines/ and references/
# (native and reference runs by the key of their inputs, reused while it holds) and cargo's build
# directories. One run at a time holds it. A run reads only its own copy of the tree and scripts.
#
# --rerun LABEL --parts "PART..." runs parts of an earlier run again with the same kernel, builds
# and references, keeps the first runs as <part>.before-rerun-<n>, and gates every part again.
set -uo pipefail
export LC_ALL=C
[[ ! -d ${HOME:-/nonexistent}/.cargo/bin ]] || PATH=$HOME/.cargo/bin:$PATH
REPO=$(cd "$(dirname "$0")/.." && pwd)
RUNTIMES=(java21 go1.22 nodejs22.2.0 php8.5.11 python3.12.3)
ALL_PARTS="gvisor lock-order census census-fuzz census-one-user census-soak agent-drills"
for rt in "${RUNTIMES[@]}"; do ALL_PARTS+=" rt-$rt"; done
MUSL=x86_64-unknown-linux-musl

usage() {
  cat >&2 <<'EOF'
usage: sentry-regression.sh --work DIR --kernel BZIMAGE --busybox BINARY --census-image FILE
                            --gvisor-image FILE (--runtime-dir DIR | --runtime-image NAME=FILE...) [options]

  --work DIR                    the work directory (runs/, baselines/, references/, build directories)
  --kernel FILE                 the guest kernel with the switcher under test
  --busybox FILE                a static busybox
  --census-image FILE           the census image
  --gvisor-image FILE           gVisor's test image (gv.ext4)
  --gvisor-rootfs FILE          the root image of gVisor's guest (default the census image)
  --runtime-dir DIR             DIR/<runtime>.ext4 for each runtime not named by --runtime-image
  --runtime-image NAME=FILE     a runtime's image (java21 go1.22 nodejs22.2.0 php8.5.11 python3.12.3)
  --label NAME                  the run's name (default <YYYYmmdd-HHMM>-<commit>)
  --sentry B --gvisor-sentry B --lock-order-sentry B --fuzzer B --oci B --agent-drills B
                                the builds as files: all six or none (none: the checkout is built)
  --reference-ref GIT-REF       build the reference from this commit
  --reference-sentry B --reference-gvisor-sentry B
                                the reference as files (both or neither; not with --reference-ref)
  --gvisor-baseline TSV         gVisor's native results made elsewhere
  --gvisor-reference TSV        gVisor's reference results made elsewhere
  --runtime-native NAME=TSV     a runtime's native results made elsewhere
  --runtime-reference NAME=TSV  a runtime's reference results made elsewhere
  --max-guests N                guests at once (default min(MemAvailable MiB / (memory + 2048), nproc / 16), >= 1)
  --gvisor-jobs N               gVisor's vCPUs and workers (default min(nproc, 32))
  --runtime-memory-mib N        a runtime guest's memory (default 32768)
  --fuzz-seconds N              the census fuzz's length (default 600)
  --proxy URL, --no-proxy HOSTS the census workloads' proxy
  --nas-tools DIR               static rclone and fusermount3 for the census's NAS workloads
  --soak-since GIT-REF          soak each output workload changed since this commit (default the reference's)
  --soak "NAME..."              soak these workloads ("" for none); not with --soak-since
  --soak-rounds N               the soak's rounds (default 30)
  --rerun LABEL --parts "PART..."
                                run these parts of run LABEL again with its builds: gvisor lock-order census
                                census-fuzz census-one-user census-soak agent-drills rt-<runtime>
EOF
  exit 2
}
bad() { echo "sentry-regression.sh: $*" >&2; exit 2; }

WORK="" KERNEL="" BUSYBOX="" CENSUS="" GVIMAGE="" GVROOT="" RT_DIR="" LABEL="" LABEL_GIVEN=no
SENTRY="" GVSENTRY="" LOSENTRY="" FUZZER="" OCI="" AGENT=""
REF_REF="" REF_SENTRY="" REF_GVSENTRY="" GV_BASELINE="" GV_REFERENCE=""
MAX_GUESTS="" GV_JOBS="" RT_MEM=32768 FUZZ_SECONDS=600 PROXY="" NO_PROXY_HOSTS="" NAS_TOOLS=""
SOAK_SINCE="" SOAK="" SOAK_GIVEN=no SOAK_ROUNDS=30 RERUN="" PARTS="" PARTS_GIVEN=no
declare -A RT_IMAGE=() RT_NATIVE=() RT_REFERENCE=()

pair() { # pair ARRAY NAME=VALUE
  local name=${2%%=*} value=${2#*=}
  [[ $2 == *=* && -n $name && -n $value ]] || bad "$2 is not NAME=VALUE"
  [[ " ${RUNTIMES[*]} " == *" $name "* ]] || bad "$name is not a runtime (${RUNTIMES[*]})"
  case $1 in
    image) RT_IMAGE[$name]=$value ;;
    native) RT_NATIVE[$name]=$value ;;
    reference) RT_REFERENCE[$name]=$value ;;
  esac
}

while (($#)); do
  [[ $1 == -h || $1 == --help ]] && usage
  [[ $1 == --* && $# -ge 2 ]] || { echo "sentry-regression.sh: $1 is no option with a value" >&2; usage; }
  case $1 in
    --work) WORK=$2 ;;
    --kernel) KERNEL=$2 ;;
    --busybox) BUSYBOX=$2 ;;
    --census-image) CENSUS=$2 ;;
    --gvisor-image) GVIMAGE=$2 ;;
    --gvisor-rootfs) GVROOT=$2 ;;
    --runtime-dir) RT_DIR=$2 ;;
    --runtime-image) pair image "$2" ;;
    --label) LABEL=$2 LABEL_GIVEN=yes ;;
    --sentry) SENTRY=$2 ;;
    --gvisor-sentry) GVSENTRY=$2 ;;
    --lock-order-sentry) LOSENTRY=$2 ;;
    --fuzzer) FUZZER=$2 ;;
    --oci) OCI=$2 ;;
    --agent-drills) AGENT=$2 ;;
    --reference-ref) REF_REF=$2 ;;
    --reference-sentry) REF_SENTRY=$2 ;;
    --reference-gvisor-sentry) REF_GVSENTRY=$2 ;;
    --gvisor-baseline) GV_BASELINE=$2 ;;
    --gvisor-reference) GV_REFERENCE=$2 ;;
    --runtime-native) pair native "$2" ;;
    --runtime-reference) pair reference "$2" ;;
    --max-guests) MAX_GUESTS=$2 ;;
    --gvisor-jobs) GV_JOBS=$2 ;;
    --runtime-memory-mib) RT_MEM=$2 ;;
    --fuzz-seconds) FUZZ_SECONDS=$2 ;;
    --proxy) PROXY=$2 ;;
    --no-proxy) NO_PROXY_HOSTS=$2 ;;
    --nas-tools) NAS_TOOLS=$2 ;;
    --soak-since) SOAK_SINCE=$2 ;;
    --soak) SOAK=$2 SOAK_GIVEN=yes ;;
    --soak-rounds) SOAK_ROUNDS=$2 ;;
    --rerun) RERUN=$2 ;;
    --parts) PARTS=$2 PARTS_GIVEN=yes ;;
    *) echo "sentry-regression.sh: unknown option $1" >&2; usage ;;
  esac
  shift 2
done

# Validation: every count, every part, the builds and the reference.
[[ -n $GV_JOBS ]] || GV_JOBS=$(($(nproc) < 32 ? $(nproc) : 32))
for count in "$GV_JOBS" "$RT_MEM" "$FUZZ_SECONDS" "$SOAK_ROUNDS" ${MAX_GUESTS:+"$MAX_GUESTS"}; do
  [[ $count =~ ^[1-9][0-9]*$ ]] || bad "$count is not a positive count"
done
if [[ -n $RERUN ]]; then
  [[ $PARTS_GIVEN == yes && -n ${PARTS// /} ]] || bad "--rerun needs --parts"
  [[ $LABEL_GIVEN == no ]] || bad "--rerun takes no --label: the run keeps its own"
  [[ $SOAK_GIVEN == no && -z $SOAK_SINCE ]] || bad "--rerun takes no --soak and no --soak-since: the run keeps its list"
  for part in $PARTS; do
    [[ " $ALL_PARTS " == *" $part "* ]] || bad "$part is no part ($ALL_PARTS)"
  done
else
  [[ $PARTS_GIVEN == no ]] || bad "--parts needs --rerun"
fi
[[ -n $WORK && -n $KERNEL && -n $BUSYBOX && -n $CENSUS && -n $GVIMAGE ]] ||
  bad "--work, --kernel, --busybox, --census-image and --gvisor-image are required"
for rt in "${RUNTIMES[@]}"; do
  [[ -n ${RT_IMAGE[$rt]:-} || -z $RT_DIR ]] || RT_IMAGE[$rt]=$RT_DIR/$rt.ext4
  [[ -n ${RT_IMAGE[$rt]:-} ]] || bad "no image of $rt: give --runtime-dir or --runtime-image $rt=FILE"
done
given=0
for b in "$SENTRY" "$GVSENTRY" "$LOSENTRY" "$FUZZER" "$OCI" "$AGENT"; do [[ -z $b ]] || given=$((given + 1)); done
((given == 0 || given == 6)) || bad "the builds as files are all six or none: $given given"
BUILDS_GIVEN=$([[ $given == 6 ]] && echo yes || echo no)
[[ -z $REF_SENTRY && -z $REF_GVSENTRY || -n $REF_SENTRY && -n $REF_GVSENTRY ]] ||
  bad "--reference-sentry and --reference-gvisor-sentry go together"
[[ -z $REF_REF || -z $REF_SENTRY ]] || bad "a reference by commit or by files, not both"
[[ -z $SOAK_SINCE || $SOAK_GIVEN == no ]] || bad "--soak or --soak-since, not both"
real() { # real VAR: the variable's path, resolved; a missing path is a usage error
  local value=${!1}
  [[ -z $value ]] && return
  value=$(realpath -e -- "$value" 2> /dev/null) || bad "no such path: ${!1}"
  printf -v "$1" '%s' "$value"
}
for v in KERNEL BUSYBOX CENSUS GVIMAGE GVROOT SENTRY GVSENTRY LOSENTRY FUZZER OCI AGENT REF_SENTRY REF_GVSENTRY \
  GV_BASELINE GV_REFERENCE NAS_TOOLS; do
  real "$v"
done
for rt in "${RUNTIMES[@]}"; do
  RT_IMAGE[$rt]=$(realpath -e -- "${RT_IMAGE[$rt]}" 2> /dev/null) || bad "no image of $rt: ${RT_IMAGE[$rt]}"
  if [[ -n ${RT_NATIVE[$rt]:-} ]]; then
    RT_NATIVE[$rt]=$(realpath -e -- "${RT_NATIVE[$rt]}" 2> /dev/null) || bad "no native results of $rt"
  fi
  if [[ -n ${RT_REFERENCE[$rt]:-} ]]; then
    RT_REFERENCE[$rt]=$(realpath -m -- "${RT_REFERENCE[$rt]}")
  fi
done
[[ -n $GVROOT ]] || GVROOT=$CENSUS

mkdir -p "$WORK" || bad "cannot make $WORK"
WORK=$(realpath -e "$WORK")
exec 9> "$WORK/.lock"
flock -n 9 || bad "another run holds $WORK"

COMMIT=$(git -C "$REPO" rev-parse --short=10 HEAD 2> /dev/null || echo unknown)
[[ -z $(git -C "$REPO" status --porcelain 2> /dev/null) ]] || COMMIT+=-dirty
if [[ -n $RERUN ]]; then
  LABEL=$RERUN
elif [[ -z $LABEL ]]; then
  LABEL=$(date +%Y%m%d-%H%M)-$COMMIT
fi
[[ $LABEL =~ ^[A-Za-z0-9._-]+$ ]] || bad "the label $LABEL holds characters other than letters, digits, . _ -"
RUN=$WORK/runs/$LABEL
if [[ -n $RERUN ]]; then
  [[ -f $RUN/inputs.txt && -d $RUN/scripts ]] || bad "$RUN holds no inputs.txt and scripts/: no run to run again"
else
  [[ ! -e $RUN ]] || bad "$RUN exists: give another --label"
  mkdir -p "$RUN"
fi
LOG=$RUN/regression.log
SC=$RUN/scripts

log() { printf '%s %s\n' "$(date +%H:%M:%S)" "$*" | tee -a "$LOG"; }
die() { log "FAIL $*"; exit 1; }
stop() {
  trap - INT TERM HUP
  log "stopped"
  local re
  re=$(printf '%s' "$WORK" | sed 's/[][\.*^$+?(){}|]/\\&/g')
  pkill -TERM -f -- "$re/(runs|baselines|references)/" 2> /dev/null
  kill 0
}
trap stop INT TERM HUP
runs_part() { [[ -z $RERUN || " $PARTS " == *" $1 "* ]]; }

digest() { # digest WORDS... FILES...
  { sha256sum < "$KERNEL"; for a in "$@"; do if [[ -f $a ]]; then stat -Lc '%n %s %Y' "$a"; else echo "$a"; fi; done; } |
    sha256sum | cut -c1-16
}
finished() { # finished DIR TSV
  [[ -f $1/res/$2 && $(cat "$1/exit-status" 2> /dev/null) == 0 ]]
}
fresh() {
  [[ ! -e $1 ]] || mv "$1" "$1.unfinished-$(date +%Y%m%d%H%M%S)"
  mkdir -p "$(dirname "$1")"
}
bytes_of() { cat "$@" | sha256sum | cut -c1-16; }
sums() { printf '%s %s' "$(sha256sum < "$1" | cut -d' ' -f1)" "$(md5sum < "$1" | cut -d' ' -f1)"; }

log "run $LABEL of $COMMIT in $WORK${RERUN:+ (again: $PARTS)}"

# The copy of the tree, and of the scripts the parts run.
if [[ -n $RERUN ]]; then
  SRC=$RUN/tree
elif [[ $BUILDS_GIVEN == yes ]]; then
  SRC=$REPO
else
  SRC=$RUN/tree
  mkdir -p "$SRC"
  (cd "$REPO" && git ls-files -z -co --exclude-standard | tar --null --ignore-failed-read -T - -cf -) |
    tar -x -m -C "$SRC" || die "cannot copy the tree into $SRC"
fi
if [[ -z $RERUN ]]; then
  mkdir -p "$SC"
  for f in sentry-census sentry-syscall-tests sentry-runtime-tests sentry-regression-gate.py \
    sentry-regression-gate.test.py sentry-lock-order.py sentry-test-host.sh sentry_binds.py sentry-binds.sh; do
    cp -a "$SRC/scripts/$f" "$SC/" || die "cannot copy scripts/$f into $SC"
  done
fi

# The host and its inputs.
host=(--kernel "$KERNEL" --busybox "$BUSYBOX" --census-image "$CENSUS" --gvisor-image "$GVIMAGE"
  --gvisor-rootfs "$GVROOT" --work-dir "$WORK")
for rt in "${RUNTIMES[@]}"; do host+=(--runtime-image "${RT_IMAGE[$rt]}"); done
# A new run that builds, or that builds its reference, checks the tools of a build too.
[[ -n $RERUN || ($BUILDS_GIVEN == yes && -z $REF_REF) ]] || host+=(--build)
bash "$SC/sentry-test-host.sh" "${host[@]}" > "$RUN/host.txt" 2>&1
grep -avE '^(ok|==)' "$RUN/host.txt" | while IFS= read -r line; do log "host: $line"; done
! grep -aq '^FAIL' "$RUN/host.txt" || die "the host check failed: $RUN/host.txt"

# build TREE TARGET BIN WITH-TESTS: the builds of one tree; a failure prints the log to read.
build() {
  local tree=$1 target=$2 bin=$3 tests=$4
  mkdir -p "$bin"
  (
    cd "$tree" || { echo "no tree $tree"; exit 1; }
    if [[ -z ${CC_x86_64_unknown_linux_musl:-} ]] && ! command -v x86_64-linux-musl-gcc > /dev/null; then
      export CC_x86_64_unknown_linux_musl=musl-gcc
    fi
    local crates=(agentrun-sentry agentrun-sentry-kernel agentrun-sentry-control agentrun-sentry-memory
      agentrun-sentry-fuzz agentrun-sentry-oci agentrun-aspace-sys)
    local oci=yes
    [[ -f crates/sentry/sentry-oci/Cargo.toml ]] || { oci=no; crates=("${crates[@]/agentrun-sentry-oci/}"); }
    local pkgs=() c
    for c in "${crates[@]}"; do [[ -z $c ]] || pkgs+=(-p "$c"); done
    local out=$target/$MUSL/release-sentry
    if [[ $tests == yes ]]; then
      CARGO_TARGET_DIR=$target cargo test --locked "${pkgs[@]}" --target "$MUSL" > "$bin/tests.log" 2>&1 ||
        { echo "the sentry's unit tests failed: $bin/tests.log"; exit 1; }
      CARGO_TARGET_DIR=$target cargo clippy --locked "${pkgs[@]}" --target "$MUSL" --all-targets -- -D warnings \
        > "$bin/clippy.log" 2>&1 || { echo "the lint failed: $bin/clippy.log"; exit 1; }
      CARGO_TARGET_DIR=$target cargo test --locked -p agentrun-linux-agent --lib --no-run --target "$MUSL" \
        --message-format=json > "$bin/agent-drills.json" 2> "$bin/agent-drills.log" ||
        { echo "the agent's test binary did not build: $bin/agent-drills.log"; exit 1; }
      local drills
      drills=$(python3 - "$bin/agent-drills.json" << 'PY'
import json, sys
found = ""
for line in open(sys.argv[1], encoding="utf-8", errors="replace"):
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if (m.get("reason") == "compiler-artifact" and m.get("executable")
            and m.get("target", {}).get("name") == "agentrun_linux_agent" and m.get("profile", {}).get("test")):
        found = m["executable"]
print(found)
PY
      )
      [[ -n $drills && -f $drills ]] || { echo "no test binary of the agent in $bin/agent-drills.json"; exit 1; }
      cp "$drills" "$bin/agent-drills"
    fi
    CARGO_TARGET_DIR=$target cargo build --locked --profile release-sentry -p agentrun-sentry -p agentrun-sentry-fuzz \
      --target "$MUSL" > "$bin/build.log" 2>&1 || { echo "the sentry did not build: $bin/build.log"; exit 1; }
    cp "$out/agentrun-sentry" "$out/agentrun-sentry-fuzz" "$bin/" || { echo "no sentry build in $out"; exit 1; }
    if [[ $oci == yes ]]; then
      CARGO_TARGET_DIR=$target cargo build --locked --profile release-sentry -p agentrun-sentry-oci --target "$MUSL" \
        >> "$bin/build.log" 2>&1 || { echo "the OCI runtime did not build: $bin/build.log"; exit 1; }
      objcopy --strip-debug "$out/agentrun-sentry-oci" "$bin/agentrun-sentry-oci" ||
        { echo "cannot strip the OCI runtime"; exit 1; }
    fi
    CARGO_TARGET_DIR=$target-gv cargo build --locked --profile release-sentry -p agentrun-sentry \
      --features report-refused-calls --target "$MUSL" > "$bin/build-gv.log" 2>&1 ||
      { echo "the sentry with report-refused-calls did not build: $bin/build-gv.log"; exit 1; }
    cp "$target-gv/$MUSL/release-sentry/agentrun-sentry" "$bin/agentrun-sentry-gv" || exit 1
    if [[ $tests == yes ]]; then
      CARGO_TARGET_DIR=$target-lo cargo build --locked --profile release-sentry -p agentrun-sentry \
        --features lock-order,report-refused-calls --target "$MUSL" > "$bin/build-lo.log" 2>&1 ||
        { echo "the lock-order sentry did not build: $bin/build-lo.log"; exit 1; }
      cp "$target-lo/$MUSL/release-sentry/agentrun-sentry" "$bin/agentrun-sentry-lo" || exit 1
    fi
    for b in agentrun-sentry agentrun-sentry-fuzz agentrun-sentry-gv; do
      mv "$bin/$b" "$bin/$b.debug" && objcopy --strip-debug "$bin/$b.debug" "$bin/$b" ||
        { echo "cannot strip $bin/$b"; exit 1; }
    done
  )
}

# The builds of the tree under test.
if [[ $BUILDS_GIVEN == no ]]; then
  B=$RUN/bin
  if [[ -z $RERUN ]]; then
    log "build of the tree under test"
    why=$(build "$SRC" "$WORK/target" "$B" yes) || die "${why:-the build failed}"
  fi
  SENTRY=$B/agentrun-sentry GVSENTRY=$B/agentrun-sentry-gv LOSENTRY=$B/agentrun-sentry-lo
  FUZZER=$B/agentrun-sentry-fuzz AGENT=$B/agent-drills OCI=$B/agentrun-sentry-oci
  [[ -f $OCI ]] || OCI=""
  for b in "$SENTRY" "$GVSENTRY" "$LOSENTRY" "$FUZZER" "$AGENT"; do
    [[ -f $b ]] || die "no build $b: give the run's builds as files"
  done
fi

# The reference.
REF_ID=""
if [[ -n $REF_REF ]]; then
  sha=$(git -C "$REPO" rev-parse --verify --quiet "$REF_REF^{commit}") || die "$REF_REF names no commit"
  REF_ID=${sha:0:12}
  RD=$WORK/references/$REF_ID
  if [[ ! -x $RD/bin/agentrun-sentry-gv ]]; then
    fresh "$RD/tree"
    mkdir -p "$RD/tree"
    log "build the reference $REF_ID"
    git -C "$REPO" archive "$sha" | tar -x -m -C "$RD/tree" || die "cannot extract $sha into $RD/tree"
    why=$(build "$RD/tree" "$WORK/target-ref" "$RD/bin" no) || die "${why:-the build of the reference failed}"
  fi
  REF_SENTRY=$RD/bin/agentrun-sentry REF_GVSENTRY=$RD/bin/agentrun-sentry-gv
elif [[ -n $REF_SENTRY ]]; then
  REF_ID=bin-$(cat "$REF_SENTRY" "$REF_GVSENTRY" | sha256sum | cut -c1-12)
fi

# Each sentry build boots once on the kernel; the first smoke also holds the fuzzer to a static ELF.
first=(--fuzzer "$FUZZER")
for s in "$SENTRY" "$GVSENTRY" "$LOSENTRY" ${REF_ID:+"$REF_SENTRY" "$REF_GVSENTRY"}; do
  if ! bash "$SC/sentry-test-host.sh" --kernel "$KERNEL" --sentry "$s" --busybox "$BUSYBOX" "${first[@]}" --smoke \
    > "$RUN/smoke.txt" 2>&1; then
    cat "$RUN/smoke.txt" >> "$LOG"
    die "$s does not run on $KERNEL"
  fi
  first=()
done
log "smoke: each sentry build runs on the kernel"

inputs() {
  echo "commit $COMMIT"
  echo "kernel $KERNEL $(sha256sum < "$KERNEL" | cut -d' ' -f1)"
  echo "binary sentry $SENTRY $(sums "$SENTRY")"
  echo "binary gvisor-sentry $GVSENTRY $(sums "$GVSENTRY")"
  echo "binary lock-order-sentry $LOSENTRY $(sums "$LOSENTRY")"
  echo "binary fuzzer $FUZZER $(sums "$FUZZER")"
  [[ -z $OCI ]] || echo "binary oci $OCI $(sums "$OCI")"
  echo "binary agent-drills $AGENT $(sums "$AGENT")"
  if [[ -n $REF_ID ]]; then
    echo "binary reference-sentry $REF_SENTRY $(sums "$REF_SENTRY")"
    echo "binary reference-gvisor-sentry $REF_GVSENTRY $(sums "$REF_GVSENTRY")"
  fi
  echo "census $CENSUS"
  echo "gvisor $GVIMAGE root $GVROOT jobs $GV_JOBS"
  if [[ -n $NAS_TOOLS ]]; then
    echo "nas-tools $NAS_TOOLS rclone $(sha256sum < "$NAS_TOOLS/rclone" | cut -d' ' -f1)" \
      "fusermount3 $(sha256sum < "$NAS_TOOLS/fusermount3" | cut -d' ' -f1)"
  fi
  local rt
  for rt in "${RUNTIMES[@]}"; do echo "runtime $rt ${RT_IMAGE[$rt]} memory $RT_MEM MiB"; done
  echo "reference ${REF_ID:-none}"
}
roles() { awk '$1 == "kernel" { print $1, $NF } $1 == "binary" { print $2, $(NF - 1), $NF }' | sort; }

if [[ -z $RERUN ]]; then
  inputs > "$RUN/inputs.txt"
else
  moved=$(diff <(roles < "$RUN/inputs.txt") <(inputs | roles)) ||
    { printf '%s\n' "$moved" >> "$LOG"; die "the kernel or a build is not that of $RUN/inputs.txt"; }
  grep -q -- '--ran-again' "$SC/sentry-regression-gate.py" ||
    die "the gate of $RUN cannot name a run again: run the whole regression"
  n=1
  while [[ -e $RUN/gate.before-rerun-$n.txt ]]; do n=$((n + 1)); done
  BEFORE=$RUN/gate.before-rerun-$n.txt
  if [[ -f $RUN/gate.txt ]]; then mv "$RUN/gate.txt" "$BEFORE"; else : > "$BEFORE"; fi
  for part in $PARTS; do
    [[ ! -e $RUN/$part ]] || mv "$RUN/$part" "$RUN/$part.before-rerun-$n"
    [[ ! -e $RUN/$part.out ]] || mv "$RUN/$part.out" "$RUN/$part.before-rerun-$n.out"
  done
fi

# The workloads that soak: each output workload changed since a commit, or those named.
soak_list() { # soak_list COMMIT
  local old=$RUN/soak-since name f
  rm -rf "$old"; mkdir -p "$old"
  git -C "$REPO" archive "$1" scripts/sentry-census/w 2> /dev/null | tar -x -C "$old" 2> /dev/null
  for f in "$SC"/sentry-census/w/*.sh; do
    name=$(basename "$f" .sh)
    [[ $name != fuzz ]] && grep -q '^# census: .*compare=output' "$f" || continue
    if ! cmp -s "$f" "$old/scripts/sentry-census/w/$name.sh"; then echo "$name"; continue; fi
    for c in "$SC"/sentry-census/w/*.c; do
      [[ -e $c ]] || continue
      grep -qF "$(basename "$c")" "$f" || continue
      cmp -s "$c" "$old/scripts/sentry-census/w/$(basename "$c")" || { echo "$name"; break; }
    done
  done
  rm -rf "$old"
}
if [[ -n $RERUN ]]; then
  SOAK=$(cat "$RUN/soak.txt" 2> /dev/null)
  [[ -n $SOAK || " $PARTS " != *" census-soak "* ]] || die "census-soak cannot run again: $RUN soaks no workload"
else
  if [[ $SOAK_GIVEN == no ]]; then
    [[ -n $SOAK_SINCE ]] || SOAK_SINCE=$REF_REF
    if [[ -n $SOAK_SINCE ]]; then
      git -C "$REPO" rev-parse --verify --quiet "$SOAK_SINCE^{commit}" > /dev/null || die "$SOAK_SINCE names no commit"
      SOAK=$(soak_list "$SOAK_SINCE")
    else
      log "warn: no workload soaks: no --soak-since, no --soak and no reference commit"
    fi
  fi
  SOAK=$(printf '%s\n' $SOAK | xargs)
  for name in $SOAK; do
    [[ -f $SC/sentry-census/w/$name.sh ]] || die "no workload $name to soak"
  done
  printf '%s\n' "$SOAK" > "$RUN/soak.txt"
fi
[[ -z $SOAK ]] || log "soak: $SOAK"

# The keys of the baselines and references.
gv_key=$(digest "$GVIMAGE" "$GVROOT" "jobs $GV_JOBS" \
  "runner $(bytes_of "$SC/sentry-syscall-tests/run.sh" "$SC/sentry-syscall-tests/guest_runner.py" "$SC/sentry_binds.py")")
rt_runner=$(bytes_of "$SC/sentry-runtime-tests/run.sh" "$SC/sentry-runtime-tests/guest_runner.py" \
  "$SC/sentry-runtime-tests/services.sh" "$SC/sentry_binds.py")
declare -A RT_KEY=()
for rt in "${RUNTIMES[@]}"; do RT_KEY[$rt]=$(digest "${RT_IMAGE[$rt]}" "memory $RT_MEM" "runner $rt_runner"); done

recorded() { grep -a '^recorded ' "$1" 2> /dev/null | tail -n 1; }
gv_run() { # gv_run DIR MODE SENTRY [OPTION...]
  local dir=$1 mode=$2 sentry=$3 rc
  shift 3
  fresh "$dir"
  bash "$SC/sentry-syscall-tests/run.sh" --image "$GVIMAGE" --kernel "$KERNEL" --sentry "$sentry" --rootfs "$GVROOT" \
    --busybox "$BUSYBOX" --report-dir "$dir" --modes "$mode" --jobs "$GV_JOBS" --case-seconds 30 "$@" > "$dir.out" 2>&1 &
  wait $! # in the background so that a stop is taken at once
  rc=$?
  log "gvisor $mode rc=$rc $(recorded "$dir.out")"
}
rt_run() { # rt_run DIR RUNTIME MODE SENTRY
  local rc
  fresh "$1"
  bash "$SC/sentry-runtime-tests/run.sh" --image "${RT_IMAGE[$2]}" --kernel "$KERNEL" --sentry "$4" \
    --busybox "$BUSYBOX" --report-dir "$1" --modes "$3" --jobs 16 --memory-mib "$RT_MEM" > "$1.out" 2>&1
  rc=$?
  log "runtime $2 $3 rc=$rc $(recorded "$1.out")"
}

# gVisor's tests, alone.
if [[ -z $GV_BASELINE ]]; then
  d=$WORK/baselines/gvisor-$gv_key
  finished "$d" native.tsv || gv_run "$d" native "$GVSENTRY"
  finished "$d" native.tsv || die "gVisor's native baseline did not finish: $d"
  GV_BASELINE=$d/res/native.tsv
fi
! runs_part gvisor || gv_run "$RUN/gvisor" sentry "$GVSENTRY"
if [[ -n $REF_ID && -z $GV_REFERENCE ]]; then
  d=$WORK/references/$REF_ID/gvisor-$gv_key
  finished "$d" sentry.tsv || gv_run "$d" sentry "$REF_GVSENTRY"
  if finished "$d" sentry.tsv; then GV_REFERENCE=$d/res/sentry.tsv; else log "warn: no reference of gVisor's run"; fi
fi
! runs_part lock-order || gv_run "$RUN/lock-order" sentry "$LOSENTRY" --lock-order

# The rest, side by side.
tasks=()
for rt in "${RUNTIMES[@]}"; do
  key=${RT_KEY[$rt]}
  [[ -n ${RT_NATIVE[$rt]:-} ]] || finished "$WORK/baselines/$rt-$key" native.tsv ||
    tasks+=("native|$rt|$WORK/baselines/$rt-$key")
  ! runs_part "rt-$rt" || tasks+=("test|$rt|$RUN/rt-$rt")
  [[ -z $REF_ID || -n ${RT_REFERENCE[$rt]:-} ]] || finished "$WORK/references/$REF_ID/$rt-$key" sentry.tsv ||
    tasks+=("reference|$rt|$WORK/references/$REF_ID/$rt-$key")
done
for kind in census census-fuzz census-one-user agent-drills; do
  ! runs_part "$kind" || tasks+=("$kind||$RUN/$kind")
done
[[ -z $SOAK ]] || ! runs_part census-soak || tasks+=("census-soak||$RUN/census-soak")

mkdir -p "$RUN/extra-fuzz" "$RUN/extra-agent"
cat > "$RUN/extra-fuzz/fuzz.sh" << 'EOF'
# census: user=root modes=sentry
# The dispatch fuzzer with its default seed, the fixed seed of the final regressions.
echo "fuzz: the default seed"
exec /sentry/agentrun-sentry-fuzz --seconds "${CENSUS_FUZZ_SECONDS:-120}"
EOF
cp "$SC/sentry-census/agent-drill.sh" "$RUN/extra-agent/" || die "no agent-drill.sh in $SC/sentry-census"

census_run() { # census_run KIND DIR
  local kind=$1 d=$2 rc args=() fuzz=(--fuzzer "$FUZZER" --fuzz-seconds "$FUZZ_SECONDS") oci=() proxy=()
  fresh "$d"
  [[ -z $OCI ]] || oci=(--oci "$OCI")
  [[ -z $PROXY ]] || proxy+=(--proxy "$PROXY")
  [[ -z $NO_PROXY_HOSTS ]] || proxy+=(--no-proxy "$NO_PROXY_HOSTS")
  case $kind in
    census-fuzz) args=(--workloads fuzz --extra "$RUN/extra-fuzz") ;;
    census-one-user) args=(--one-user) ;;
    census-soak) args=(--workloads "$SOAK" --rounds "$SOAK_ROUNDS") fuzz=() ;;
    agent-drills) args=(--extra "$RUN/extra-agent" --workloads agent-drill) fuzz=() oci=(--oci "$AGENT") ;;
  esac
  [[ $kind == census-fuzz || $kind == agent-drills || -z $NAS_TOOLS ]] || args+=(--nas-tools "$NAS_TOOLS")
  bash "$SC/sentry-census/run.sh" --image "$CENSUS" --kernel "$KERNEL" --sentry "$SENTRY" --busybox "$BUSYBOX" \
    --report-dir "$d" "${fuzz[@]}" "${oci[@]}" "${args[@]}" "${proxy[@]}" > "$d.out" 2>&1
  rc=$?
  log "$kind rc=$rc"
}
task() { # task KIND|RUNTIME|DIR
  local kind rt dir
  IFS='|' read -r kind rt dir <<< "$1"
  case $kind in
    native) rt_run "$dir" "$rt" native "$SENTRY" ;;
    test) rt_run "$dir" "$rt" sentry "$SENTRY" ;;
    reference) rt_run "$dir" "$rt" sentry "$REF_SENTRY" ;;
    *) census_run "$kind" "$dir" ;;
  esac
}

if [[ -z $MAX_GUESTS ]]; then
  avail=$(awk '$1 == "MemAvailable:" { print int($2 / 1024) }' /proc/meminfo)
  by_memory=$((avail / (RT_MEM + 2048))) by_cpus=$(($(nproc) / 16))
  MAX_GUESTS=$((by_memory < by_cpus ? by_memory : by_cpus))
  ((MAX_GUESTS >= 1)) || MAX_GUESTS=1
fi
log "${#tasks[@]} guests side by side, at most $MAX_GUESTS at once"
for t in "${tasks[@]}"; do
  while (($(jobs -rp | wc -l) >= MAX_GUESTS)); do wait -n; done
  task "$t" &
  sleep 1
done
wait

# The gate.
gate=(--inputs "$RUN/inputs.txt" --gvisor "$RUN/gvisor" --gvisor-baseline "$GV_BASELINE")
[[ -z $GV_REFERENCE ]] || gate+=(--gvisor-reference "$GV_REFERENCE")
[[ -n $REF_ID || -n $GV_REFERENCE ]] || log "warn: no reference: each failure counts"
gate+=(--census "$RUN/census" --census-fuzz "$RUN/census-fuzz" --census-one-user "$RUN/census-one-user")
[[ -z $SOAK ]] || gate+=(--census-soak "$RUN/census-soak")
for rt in "${RUNTIMES[@]}"; do
  key=${RT_KEY[$rt]}
  native=${RT_NATIVE[$rt]:-$WORK/baselines/$rt-$key/res/native.tsv}
  reference=""
  if [[ -n ${RT_REFERENCE[$rt]:-} ]]; then
    if [[ -f ${RT_REFERENCE[$rt]} ]]; then reference=${RT_REFERENCE[$rt]}; else log "warn: no reference results of $rt: ${RT_REFERENCE[$rt]}"; fi
  elif [[ -n $REF_ID ]]; then
    if finished "$WORK/references/$REF_ID/$rt-$key" sentry.tsv; then
      reference=$WORK/references/$REF_ID/$rt-$key/res/sentry.tsv
    else
      log "warn: the reference run of $rt did not finish: each of its failures counts"
    fi
  fi
  gate+=(--runtime "$rt=$RUN/rt-$rt,$native${reference:+,$reference}")
done
gate+=(--lock-order "$RUN/lock-order" --agent-drills "$RUN/agent-drills")
if [[ -n $RERUN ]]; then
  printf '%s\n' $PARTS >> "$RUN/ran-again.txt"
  gate+=(--ran-again "$(sort -u "$RUN/ran-again.txt" | xargs)" --gate-before "$BEFORE")
fi
python3 "$SC/sentry-regression-gate.py" "${gate[@]}" > "$RUN/gate.txt" 2>&1
code=$?
tee -a "$LOG" < "$RUN/gate.txt"
exit "$code"
