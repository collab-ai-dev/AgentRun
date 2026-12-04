#!/usr/bin/env bash
# The OverlayBD differential: AgentRun's layers through the pinned upstream release's tools, and
# the upstream tools' layers through AgentRun's reader, with e2fsck and debugfs judging the disk.
#
# Linux only. It runs as root to build a chroot from the pinned Ubuntu base and install the
# pinned OverlayBD package into it; every upstream tool runs inside the chroot as an
# unprivileged user (65534). Every download is checked against its pinned SHA-256 before use.
# AgentRun's side is the `overlaybd_corpus` example of agentrun-layer-codec, run on the host.
#
# Cases:
#   upstream reads AgentRun's layers   overlaybd-commit --commit_sealed over the raw corpus layer
#                                      (raw, ZFile LZ4 4 and 64 KiB, ZFile zstd), each read back
#                                      by AgentRun; overlaybd-zfile -x over AgentRun's ZFiles (LZ4
#                                      4 and 64 KiB, zstd 16 KiB). Upstream holds a frame in a
#                                      65,536-byte buffer, so at 64 KiB it refuses a block that
#                                      does not compress whoever wrote it: where it refuses
#                                      AgentRun's ZFile, the case passes only if it refuses its
#                                      own ZFile of the same layer and block size alike.
#   AgentRun reads upstream's layers   overlaybd-zfile (LZ4 4 and 64 KiB) of the raw layer
#   create, apply, commit, resize      an ext4 base AgentRun encoded; overlaybd-create, -apply,
#                                      -commit and -resize over it; AgentRun flattens the chain;
#                                      e2fsck and debugfs judge the disk
#
# Environment:
#   AGENTRUN_CORPUS_TOOL    a built overlaybd_corpus example (else it is built with cargo)
#   AGENTRUN_INTEROP_CACHE  where pinned downloads are kept (default ~/.cache/agentrun/overlaybd)
#   AGENTRUN_INTEROP_KEEP   when 1, the work directory is kept
#
# It fails, naming the cause, wherever it cannot run; a case it cannot judge is a failure,
# never a pass. A case that fails does not stop the others; the last line lists every failure.
set -euo pipefail
export LC_ALL=C

# ---- pins
readonly OVERLAYBD_VERSION=1.0.18
readonly OVERLAYBD_BUILD=20260710.cee2186
readonly OVERLAYBD_URL_BASE="https://github.com/containerd/overlaybd/releases/download/v${OVERLAYBD_VERSION}"
readonly OVERLAYBD_SHA256_X86_64=f7d307cfa22d9abf00261efa95ddded73b32b689fed2e2e11b6a83c64a4f6a90
readonly OVERLAYBD_SHA256_AARCH64=1854bb9a17cd79e32aa0b05e53c91ac8128f9cebf9e735b35957de668f2ca698
# The upstream source archive of the same release (not used to build; pinned for the record).
readonly OVERLAYBD_SOURCE_SHA256=bfddbcb328296c25dca0ce6d34c7c334306dd6ee230cec903c78bd83ab033dda
readonly UBUNTU_BASE_VERSION=24.04.4
readonly UBUNTU_BASE_URL_BASE="https://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release"
readonly UBUNTU_BASE_SHA256_AMD64=c1e67ef7b17a6300e136118bd1dc04725009cb376c1aad10abcf8cd453628d58
readonly UBUNTU_BASE_SHA256_ARM64=04207713ece899c3740823d33690441ad3a7f0ded1101aca744e2b0f37ac7ff2
readonly UNPRIVILEGED=65534:65534

fail() {
    echo "differential: cannot run: $*" >&2
    exit 1
}

# ---- preconditions
[ "$(uname -s)" = Linux ] || fail "it needs Linux; this host is $(uname -s)"
case "$(uname -m)" in
    x86_64) arch=x86_64 deb_sha=$OVERLAYBD_SHA256_X86_64 base_arch=amd64 base_sha=$UBUNTU_BASE_SHA256_AMD64 ;;
    aarch64) arch=aarch64 deb_sha=$OVERLAYBD_SHA256_AARCH64 base_arch=arm64 base_sha=$UBUNTU_BASE_SHA256_ARM64 ;;
    *) fail "no pinned release for $(uname -m)" ;;
esac
[ "$(id -u)" -eq 0 ] || fail "it needs root to build the chroot (the upstream tools still run unprivileged)"
for command in curl sha256sum tar chroot mount umount cmp truncate; do
    command -v "$command" >/dev/null 2>&1 || fail "$command is not on PATH"
done

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"

tool="${AGENTRUN_CORPUS_TOOL:-}"
if [ -z "$tool" ]; then
    command -v cargo >/dev/null 2>&1 \
        || fail "cargo is not on PATH; build the overlaybd_corpus example and set AGENTRUN_CORPUS_TOOL"
    (cd "$repo" && cargo build --quiet --release -p agentrun-layer-codec --example overlaybd_corpus) \
        || fail "the overlaybd_corpus example does not build"
    tool="${CARGO_TARGET_DIR:-$repo/target}/release/examples/overlaybd_corpus"
fi
[ -x "$tool" ] || fail "the corpus tool is not at $tool"

# ---- pinned downloads
cache="${AGENTRUN_INTEROP_CACHE:-${HOME:-/root}/.cache/agentrun/overlaybd}"
mkdir -p "$cache" || fail "cannot make the cache $cache"

fetch() {
    local url="$1" sha="$2" out="$3"
    if [ -f "$out" ] && [ "$(sha256sum "$out" | cut -d' ' -f1)" = "$sha" ]; then
        return 0
    fi
    rm -f "$out.part"
    curl -fsSL --retry 3 -o "$out.part" "$url" || fail "cannot download $url"
    local got
    got="$(sha256sum "$out.part" | cut -d' ' -f1)"
    if [ "$got" != "$sha" ]; then
        rm -f "$out.part"
        fail "$url has SHA-256 $got, not the pinned $sha"
    fi
    mv "$out.part" "$out"
}

deb_name="overlaybd-${OVERLAYBD_VERSION}-${OVERLAYBD_BUILD}.ubuntu1.24.04.${arch}.deb"
base_name="ubuntu-base-${UBUNTU_BASE_VERSION}-base-${base_arch}.tar.gz"
fetch "$OVERLAYBD_URL_BASE/$deb_name" "$deb_sha" "$cache/$deb_name"
fetch "$UBUNTU_BASE_URL_BASE/$base_name" "$base_sha" "$cache/$base_name"

# ---- the chroot
work="$(mktemp -d /var/tmp/agentrun-overlaybd.XXXXXX)" || fail "cannot make a work directory"
root="$work/root"
mounted=()
cleanup() {
    local m
    for m in "${mounted[@]}"; do
        umount -l "$m" 2>/dev/null || true
    done
    if [ "${AGENTRUN_INTEROP_KEEP:-0}" = 1 ]; then
        echo "differential: kept $work" >&2
    else
        rm -rf --one-file-system "$work"
    fi
}
trap cleanup EXIT

mkdir -p "$root"
tar -xzf "$cache/$base_name" -C "$root" --numeric-owner || fail "cannot unpack the Ubuntu base"
cp /etc/resolv.conf "$root/etc/resolv.conf" || fail "cannot give the chroot a resolver"
mount -t proc proc "$root/proc" || fail "cannot mount /proc in the chroot"
mounted+=("$root/proc")
mount --bind /dev "$root/dev" || fail "cannot bind /dev into the chroot"
mounted+=("$root/dev")
cp "$cache/$deb_name" "$root/tmp/overlaybd.deb"
chroot "$root" /usr/bin/env DEBIAN_FRONTEND=noninteractive apt-get -qq update \
    || fail "apt-get update in the chroot failed (it needs the network)"
chroot "$root" /usr/bin/env DEBIAN_FRONTEND=noninteractive \
    apt-get -qq install -y --no-install-recommends /tmp/overlaybd.deb e2fsprogs ca-certificates >/dev/null \
    || fail "cannot install the pinned OverlayBD package, e2fsprogs and CA certificates (the image service refuses to start without them) in the chroot"
chroot "$root" dpkg-query -W -f='${Version}\n' overlaybd | grep -q "^${OVERLAYBD_VERSION}-" \
    || fail "the chroot's OverlayBD is not ${OVERLAYBD_VERSION}"

w="$root/work"
mkdir -p "$w"
chown "$UNPRIVILEGED" "$w"
cat >"$w/overlaybd.json" <<'JSON'
{
    "logConfig": {"logLevel": 1, "logPath": "/work/overlaybd.log"},
    "cacheConfig": {"cacheType": "file", "cacheDir": "/work/registry_cache", "cacheSizeGB": 1},
    "gzipCacheConfig": {"enable": false, "cacheDir": "/work/gzip_cache", "cacheSizeGB": 1},
    "credentialConfig": {"mode": "file", "path": "/work/cred.json"},
    "ioEngine": 0,
    "download": {"enable": false},
    "p2pConfig": {"enable": false},
    "exporterConfig": {"enable": false},
    "enableAudit": false,
    "registryFsVersion": "v2",
    "serviceConfig": {"enable": false}
}
JSON
echo '{"auths": {}}' >"$w/cred.json"
chown -R "$UNPRIVILEGED" "$w"

# Runs a command inside the chroot as the unprivileged user, in /work.
up() {
    chroot --userspec="$UNPRIVILEGED" "$root" /usr/bin/env -i HOME=/work \
        PATH=/opt/overlaybd/bin:/usr/sbin:/usr/bin:/sbin:/bin LD_LIBRARY_PATH=/opt/overlaybd/lib \
        /bin/sh -c 'cd /work && exec "$@"' sh "$@"
}

# Runs e2fsprogs inside the chroot as the unprivileged user, in /work, with the distribution's own
# libext2fs: the OverlayBD package ships a patched libext2fs under /opt/overlaybd/lib that makes
# and judges another filesystem than the distribution's tools do.
fs() {
    chroot --userspec="$UNPRIVILEGED" "$root" /usr/bin/env -i HOME=/work \
        PATH=/usr/sbin:/usr/bin:/sbin:/bin \
        /bin/sh -c 'cd /work && exec "$@"' sh "$@"
}

# Runs AgentRun's tool on the host over files of /work, owned by the unprivileged user after.
ours() {
    "$tool" "$@"
    chown -R "$UNPRIVILEGED" "$w"
}

passed=()
failed=()
case_pass() { passed+=("$1"); echo "PASS $1"; }
case_fail() { failed+=("$1"); echo "FAIL $1: $2"; }

# ---- the corpus
ours write "$w/corpus" || fail "AgentRun's corpus writer failed"
disk_sha="$(sha256sum "$w/corpus/disk.img" | cut -d' ' -f1)"

# Flattens layers with AgentRun's reader; answers whether the disk is the corpus's.
reads_as_disk() {
    local got
    got="$("$tool" flatten "$w/flat.img" "$@" 2>&1)" || { echo "$got"; return 1; }
    rm -f "$w/flat.img"
    [ "$got" = "$disk_sha" ] || { echo "reads as $got, not $disk_sha"; return 1; }
}

# ---- upstream reads AgentRun's layers; AgentRun reads what upstream wrote of them
commit_case() {
    local name="$1"; shift
    local out="corpus/upstream.$name"
    local log
    if ! log="$(up overlaybd-commit "$@" --commit_sealed corpus/agentrun.lsmt "$out" 2>&1)"; then
        case_fail "commit-$name" "overlaybd-commit refused AgentRun's layer: $log"
        return
    fi
    if log="$(reads_as_disk "$w/$out")"; then
        case_pass "commit-$name"
    else
        case_fail "commit-$name" "AgentRun's reader over upstream's layer: $log"
    fi
}
commit_case raw
commit_case lz4-4k -z --bs 4
commit_case lz4-64k -z --bs 64
commit_case zstd -z --algorithm zstd --bs 4

# The frame upstream's reader cannot hold, as its log names it.
readonly FRAME_OVERFLOW='inner buffer offset ([0-9]*) + compressed size ([0-9]*) overflow'

for zf in lz4-4k lz4-64k zstd-16k; do
    if log="$(up overlaybd-zfile -x "corpus/agentrun.$zf.zfile" "corpus/extracted.$zf" 2>&1)"; then
        if cmp -s "$w/corpus/extracted.$zf" "$w/corpus/agentrun.lsmt"; then
            case_pass "zfile-extract-$zf"
        else
            case_fail "zfile-extract-$zf" "upstream's extraction of AgentRun's ZFile is not the raw layer"
        fi
        continue
    fi
    ours_refusal="$(grep -o "$FRAME_OVERFLOW" <<<"$log" | head -1 || true)"
    if [ -z "$ours_refusal" ]; then
        case_fail "zfile-extract-$zf" "upstream refuses AgentRun's ZFile: $log"
        continue
    fi
    # Upstream's own ZFile of the same layer at the same block size and codec.
    bs="${zf#*-}"
    bs="${bs%k}"
    algorithm="${zf%%-*}"
    if ! log="$(up overlaybd-zfile --bs "$bs" --algorithm "$algorithm" corpus/agentrun.lsmt "corpus/own.$zf.zfile" 2>&1)"; then
        case_fail "zfile-extract-$zf" "overlaybd-zfile cannot write its own ZFile to compare: $log"
        continue
    fi
    if log="$(up overlaybd-zfile -x "corpus/own.$zf.zfile" "corpus/own-extracted.$zf" 2>&1)"; then
        case_fail "zfile-extract-$zf" "upstream refuses AgentRun's ZFile ($ours_refusal) but reads its own"
    elif own_refusal="$(grep -o "$FRAME_OVERFLOW" <<<"$log" | head -1)"; then
        echo "zfile-extract-$zf: upstream refuses its own ZFile of the layer alike: $own_refusal (AgentRun's: $ours_refusal)"
        case_pass "zfile-extract-$zf"
    else
        case_fail "zfile-extract-$zf" "upstream refuses AgentRun's ZFile ($ours_refusal), and its own otherwise: $log"
    fi
done

# ---- AgentRun reads upstream's ZFiles
for bs in 4 64; do
    name="zfile-upstream-lz4-${bs}k"
    if ! log="$(up overlaybd-zfile --bs "$bs" corpus/agentrun.lsmt "corpus/upstream.$bs.zfile" 2>&1)"; then
        case_fail "$name" "overlaybd-zfile failed: $log"
        continue
    fi
    if ours unzfile "$w/corpus/upstream.$bs.zfile" "$w/corpus/ours.$bs.raw" \
        && cmp -s "$w/corpus/ours.$bs.raw" "$w/corpus/agentrun.lsmt" \
        && log="$(reads_as_disk "$w/corpus/upstream.$bs.zfile")"; then
        case_pass "$name"
    else
        case_fail "$name" "AgentRun's reader over upstream's ZFile: ${log:-decoded bytes differ}"
    fi
done

# ---- create, apply, commit, resize over an ext4 base AgentRun encoded
ext4_case() {
    local base="$1" block="${2:-}"
    local name="ext4-$base"
    local content="agentrun overlaybd differential"
    rm -f "$w/base.img"
    fs truncate -s 1G base.img || { case_fail "$name" "cannot make the base image"; return; }
    fs mkfs.ext4 -F -q -b 4096 -E lazy_itable_init=0,lazy_journal_init=0 base.img \
        || { case_fail "$name" "mkfs.ext4 failed"; return; }
    # shellcheck disable=SC2086
    ours encode "$w/base.img" "$w/$base" $block || { case_fail "$name" "AgentRun cannot encode the base"; return; }
    mkdir -p "$w/src"
    printf '%s\n' "$content" >"$w/src/hello.txt"
    tar -cf "$w/layer.tar" -C "$w/src" hello.txt
    chown -R "$UNPRIVILEGED" "$w"
    rm -f "$w"/upper*.data "$w"/upper*.index "$w/applied.lsmt" "$w/resized.lsmt"
    cat >"$w/apply.json" <<JSON
{"lowers": [{"file": "/work/$base"}], "upper": {"index": "/work/upper.index", "data": "/work/upper.data"}, "resultFile": "/work/apply.result"}
JSON
    cat >"$w/resize.json" <<JSON
{"lowers": [{"file": "/work/$base"}, {"file": "/work/applied.lsmt"}], "upper": {"index": "/work/upper2.index", "data": "/work/upper2.data"}, "resultFile": "/work/resize.result"}
JSON
    chown -R "$UNPRIVILEGED" "$w"
    local log
    log="$(up overlaybd-create upper.data upper.index 1 2>&1)" \
        || { case_fail "$name" "overlaybd-create: $log"; return; }
    log="$(up overlaybd-apply --service_config_path /work/overlaybd.json layer.tar apply.json 2>&1)" \
        || { case_fail "$name" "overlaybd-apply over AgentRun's base: $log"; return; }
    log="$(up overlaybd-commit upper.data upper.index applied.lsmt 2>&1)" \
        || { case_fail "$name" "overlaybd-commit: $log"; return; }
    log="$(up overlaybd-create upper2.data upper2.index 2 2>&1)" \
        || { case_fail "$name" "overlaybd-create: $log"; return; }
    log="$(up overlaybd-resize --config resize.json --size 2 --service_config_path /work/overlaybd.json 2>&1)" \
        || { case_fail "$name" "overlaybd-resize over AgentRun's base: $log"; return; }
    log="$(up overlaybd-commit upper2.data upper2.index resized.lsmt 2>&1)" \
        || { case_fail "$name" "overlaybd-commit: $log"; return; }
    log="$("$tool" flatten "$w/flat.img" "$w/$base" "$w/applied.lsmt" "$w/resized.lsmt" 2>&1)" \
        || { case_fail "$name" "AgentRun's reader over the chain: $log"; return; }
    chown "$UNPRIVILEGED" "$w/flat.img"
    log="$(fs e2fsck -fn flat.img 2>&1)" \
        || { case_fail "$name" "e2fsck judges the disk AgentRun read unsound: $log"; return; }
    local got
    got="$(fs debugfs -R 'cat /hello.txt' flat.img 2>/dev/null)" || got=""
    [ "$got" = "$content" ] \
        || { case_fail "$name" "debugfs does not find the applied file in the disk AgentRun read"; return; }
    local blocks
    blocks="$(fs dumpe2fs -h flat.img 2>/dev/null | sed -n 's/^Block count: *//p')"
    [ "${blocks:-0}" -gt 262144 ] \
        || { case_fail "$name" "the resized filesystem is not larger than 1 GiB in the disk AgentRun read"; return; }
    rm -f "$w/flat.img"
    case_pass "$name"
}
ext4_case base.lsmt
ext4_case base.zfile 16384

# ---- the verdict
echo "differential: overlaybd ${OVERLAYBD_VERSION} (${OVERLAYBD_BUILD}, ${arch}); ${#passed[@]} passed, ${#failed[@]} failed"
[ "${#passed[@]}" -gt 0 ] || { echo "differential: no case passed" >&2; exit 1; }
if [ "${#failed[@]}" -gt 0 ]; then
    echo "differential: failed: ${failed[*]}" >&2
    exit 1
fi
