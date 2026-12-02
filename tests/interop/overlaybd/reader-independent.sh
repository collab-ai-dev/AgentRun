#!/usr/bin/env bash
# The reader-independent half of the OverlayBD conformance corpus. It needs no OverlayBD binary:
#   1. AgentRun's encoder writes the corpus (an expected disk made without the codec, the disk
#      as a raw LSMT layer, as ZFile LZ4 layers of 4 and 64 KiB blocks and as a ZFile zstd
#      layer of 16 KiB blocks);
#   2. AgentRun's reader reads every corpus layer back and must give the expected disk, and each
#      ZFile must decode to the raw layer;
#   3. a second write gives the same bytes, and the expected disk and the raw layer have their
#      pinned digests (the raw layout does not depend on the compressor);
#   4. the layer vectors decode as their expected files say.
# It exits non-zero, naming the cause, wherever it cannot run or a check fails.
set -euo pipefail
export LC_ALL=C

# The digests of the corpus's expected disk and raw LSMT layer.
readonly DISK_SHA256=b6cfbb01f4511797cbf48d9b4d435f9e9519cdf6298ae91a627ca57bd777ca1b
readonly RAW_LAYER_SHA256=3660a9d211ec32befee30464883a7a29b0de4f7f3f5f73de1fe95e948dfbbead

fail() {
    echo "reader-independent: FAIL: $*" >&2
    exit 1
}

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"

command -v cargo >/dev/null 2>&1 || fail "cargo is not on PATH"
if command -v sha256sum >/dev/null 2>&1; then
    sha256_of() { sha256sum "$1" | cut -d' ' -f1; }
elif command -v shasum >/dev/null 2>&1; then
    sha256_of() { shasum -a 256 "$1" | cut -d' ' -f1; }
else
    fail "neither sha256sum nor shasum is on PATH"
fi

work="$(mktemp -d "${TMPDIR:-/tmp}/agentrun-overlaybd.XXXXXX")" || fail "cannot make a work directory"
trap 'rm -rf "$work"' EXIT

cd "$root"
cargo build --quiet -p agentrun-layer-codec --example overlaybd_corpus \
    || fail "the corpus tool does not build"
target_dir="${CARGO_TARGET_DIR:-$root/target}"
tool="$target_dir/debug/examples/overlaybd_corpus"
[ -x "$tool" ] || fail "the corpus tool is not at $tool"

checks=0

"$tool" write "$work/corpus" || fail "the corpus writer failed"
"$tool" verify "$work/corpus" || fail "AgentRun's reader does not read the corpus back as its disk"
checks=$((checks + 1))

"$tool" write "$work/again" || fail "the second corpus write failed"
cmp -s "$work/corpus/SHA256SUMS" "$work/again/SHA256SUMS" \
    || fail "two writes of the corpus differ: the encoder is not deterministic"
checks=$((checks + 1))

[ "$(sha256_of "$work/corpus/disk.img")" = "$DISK_SHA256" ] \
    || fail "the expected disk is not the pinned one: the corpus changed"
[ "$(sha256_of "$work/corpus/agentrun.lsmt")" = "$RAW_LAYER_SHA256" ] \
    || fail "the raw LSMT layer is not the pinned one: the writer's layout changed"
checks=$((checks + 1))

cargo test --quiet -p agentrun-layer-codec --test vectors \
    || fail "the layer vectors do not decode as expected"
checks=$((checks + 1))

[ "$checks" -gt 0 ] || fail "no check ran"
echo "reader-independent: $checks checks passed"
