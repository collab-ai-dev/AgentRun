#!/usr/bin/env bash
# Builds Cloud Hypervisor from the upstream subtree of a checkout and publishes it, read-only,
# under a name that carries the digest of the sources and build choices it was built from and the
# digest of its own bytes.
#
# usage: scripts/install-cloud-hypervisor-build.sh [--install-dir DIR] [--source-dir DIR]
#          [--source-digest] [--no-build]
#
#   --install-dir DIR   where binaries and their records are published (default /var/lib/agentrun/vmm)
#   --source-dir DIR    another tree's upstream/cloud-hypervisor (the base of an A/B run); that
#                       tree's own stage, patch series and toolchain pin are used
#   --source-digest     print the source digest and exit; needs neither Linux nor docker nor a build
#   --no-build          print the published binary of this exact source, or fail; never builds
#
# The source digest is the stage's digest (`scripts/upstream.py stage`) folded, in this order, with
# every build choice: the workspace's pinned toolchain, the features (`default,local-cow`: the
# local COW image type, the memory layers of a restore and a capture, and the update of a paused
# drive, all of which the node's driver requires), `opt-level=3` (the VMM handles every exit and
# device request of its guest, and its text is one copy in the page cache shared by every VMM) and
# `strip=debuginfo` (the symbol table stays, so a crash in the VMM names its function; the table
# sits in no loaded segment, so a running VMM maps none of it). A build with other choices is
# another build of the same source, and gets another name.
#
# Published as `cloud-hypervisor-v<release>-<arch>-source-sha256-<source>-binary-sha256-<binary>`,
# with the record `cloud-hypervisor-<arch>-source-sha256-<source>.env`. The binary names its
# source in its own version: `cloud-hypervisor v<release>-agentrun.<upstream commit>.<source>`,
# each 12 hex digits.
#
# The path of the published binary is the only thing written to stdout; every message goes to
# stderr, so callers capture stdout as the path.
#
# Environment: CARGO_BUILD_JOBS bounds the build's parallelism; http_proxy, https_proxy, no_proxy
# and their upper-case forms pass into the build container.
set -euo pipefail
export LC_ALL=C

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
NAME=install-cloud-hypervisor-build
FEATURES=default,local-cow
OPT_LEVEL=3
STRIP=debuginfo

say() {
    echo "$NAME: $*" >&2
}

fail() {
    echo "$NAME: $*" >&2
    exit 1
}

usage() {
    sed -n '/^# usage:/,/^# *$/p' "$0" | sed 's/^# \{0,1\}//' >&2
    exit 2
}

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

sha256_text() {
    if command -v sha256sum >/dev/null 2>&1; then
        printf '%s' "$1" | sha256sum | cut -d' ' -f1
    else
        printf '%s' "$1" | shasum -a 256 | cut -d' ' -f1
    fi
}

# fold <digest> <name> <value>: a build choice folded into a digest.
fold() {
    sha256_text "$1:$2=$3"
}

install_dir=/var/lib/agentrun/vmm
source_dir=
digest_only=0
no_build=0
while [ $# -gt 0 ]; do
    case "$1" in
        --install-dir) [ $# -ge 2 ] || usage; install_dir=$2; shift 2 ;;
        --source-dir) [ $# -ge 2 ] || usage; source_dir=$2; shift 2 ;;
        --source-digest) digest_only=1; shift ;;
        --no-build) no_build=1; shift ;;
        -h | --help) usage ;;
        *) say "unknown argument $1"; usage ;;
    esac
done

# The tree: this checkout, or the one whose upstream/cloud-hypervisor --source-dir names.
if [ -n "$source_dir" ]; then
    [ -d "$source_dir" ] || fail "--source-dir $source_dir is not a directory"
    source_dir=$(cd "$source_dir" && pwd)
    tree_root=$(cd "$source_dir/../.." && pwd)
    if [ "$(basename "$source_dir")" != cloud-hypervisor ] \
        || [ "$(basename "$(dirname "$source_dir")")" != upstream ] \
        || [ ! -f "$tree_root/scripts/upstream.py" ]; then
        fail "$source_dir is not the upstream/cloud-hypervisor of a tree with scripts/upstream.py"
    fi
else
    tree_root=$(cd "$here/.." && pwd)
    source_dir=$tree_root/upstream/cloud-hypervisor
fi
[ -d "$source_dir" ] || fail "no Cloud Hypervisor subtree at $source_dir"
[ -f "$tree_root/rust-toolchain.toml" ] || fail "$tree_root has no rust-toolchain.toml"
command -v python3 >/dev/null || fail "python3 is required"

work=$(mktemp -d "${TMPDIR:-/tmp}/agentrun-cloud-hypervisor-build.XXXXXX")
cleanup() {
    if [ -d "$work" ]; then
        chmod -R u+w "$work" 2>/dev/null || true
        rm -rf "$work"
    fi
}
trap cleanup EXIT

# Stage, then digest: the digest covers every file staged, and nothing a build writes.
stage_log=$(python3 -I "$tree_root/scripts/upstream.py" stage cloud-hypervisor "$work" 2>&1) \
    || { printf '%s\n' "$stage_log" >&2; fail "the stage of $source_dir failed"; }
printf '%s\n' "$stage_log" >&2
stage_digest=$(printf '%s\n' "$stage_log" | sed -n 's/.*sources sha256 \([0-9a-f]\{64\}\).*/\1/p' | tail -1)
[[ "$stage_digest" =~ ^[0-9a-f]{64}$ ]] || fail "the stage reported no sources digest"
stage=$work/cloud-hypervisor
[ -d "$stage" ] || fail "the stage holds no cloud-hypervisor tree"

# The staged first-party crates compile with the workspace's pin: the pin is a build input.
toolchain=$(python3 -I - "$tree_root/rust-toolchain.toml" <<'PY'
import sys
import tomllib

with open(sys.argv[1], "rb") as handle:
    print(tomllib.load(handle)["toolchain"]["channel"])
PY
) || fail "cannot read toolchain.channel from $tree_root/rust-toolchain.toml"
[ -n "$toolchain" ] || fail "$tree_root/rust-toolchain.toml pins no toolchain channel"

# Every build choice, folded in this order.
source_digest=$(fold "$stage_digest" toolchain "$toolchain")
source_digest=$(fold "$source_digest" features "$FEATURES")
source_digest=$(fold "$source_digest" opt-level "$OPT_LEVEL")
source_digest=$(fold "$source_digest" strip "$STRIP")

if [ "$digest_only" = 1 ]; then
    echo "$source_digest"
    exit 0
fi

# Everything below runs on Linux only.
[ "$(uname -s)" = Linux ] || fail "Cloud Hypervisor is built and published on Linux only"
arch=$(uname -m)
case "$arch" in
    x86_64 | aarch64) ;;
    arm64) arch=aarch64 ;;
    *) fail "no Cloud Hypervisor build for $arch" ;;
esac
command -v flock >/dev/null || fail "flock is required"

# The upstream commit the subtree imported, from the record beside the subtrees: the table row of
# cloud-hypervisor/ carries the pin each import leaves in its git-subtree-split trailer.
upstream_commit=$(grep -E '^\| *`cloud-hypervisor/` *\|' "$tree_root/upstream/README.md" 2>/dev/null \
    | grep -oE '[0-9a-f]{40}' | head -1 || true)
[[ "$upstream_commit" =~ ^[0-9a-f]{40}$ ]] \
    || fail "$tree_root/upstream/README.md names no upstream commit for cloud-hypervisor/"
extra_version=agentrun.${upstream_commit:0:12}.${source_digest:0:12}

if [ "$no_build" = 1 ]; then
    [ -d "$install_dir" ] || fail "Cloud Hypervisor of source $source_digest is not published: no $install_dir"
else
    mkdir -p "$install_dir"
fi
install_dir=$(cd "$install_dir" && pwd)
record=$install_dir/cloud-hypervisor-$arch-source-sha256-$source_digest.env

# One lock per digest; a reader that cannot open it (a read-only directory) reads without it.
lock=$install_dir/.cloud-hypervisor-$arch-source-sha256-$source_digest.lock
if [ "$no_build" = 1 ]; then
    if { exec 9>>"$lock"; } 2>/dev/null; then flock 9; fi
else
    exec 9>"$lock"
    flock 9
fi

# read_record: whether the record names a published binary of exactly this source.
published=
read_record() {
    local AGENTRUN_CLOUD_HYPERVISOR='' AGENTRUN_CLOUD_HYPERVISOR_VERSION=''
    local AGENTRUN_CLOUD_HYPERVISOR_SHA256='' AGENTRUN_CLOUD_HYPERVISOR_SOURCE_SHA256=''
    local AGENTRUN_CLOUD_HYPERVISOR_TOOLCHAIN='' AGENTRUN_CLOUD_HYPERVISOR_BUILD_IMAGE=''
    local AGENTRUN_CLOUD_HYPERVISOR_UPSTREAM_COMMIT='' AGENTRUN_CLOUD_HYPERVISOR_FEATURES=''
    local mode binary
    [ -f "$record" ] && [ ! -L "$record" ] || return 1
    mode=$(stat -c %a "$record") || return 1
    (((8#$mode & 0222) == 0)) || return 1
    # shellcheck disable=SC1090
    . "$record" || return 1
    [ "$AGENTRUN_CLOUD_HYPERVISOR_SOURCE_SHA256" = "$source_digest" ] || return 1
    binary=$AGENTRUN_CLOUD_HYPERVISOR
    [ -n "$binary" ] && [ -f "$binary" ] && [ ! -L "$binary" ] && [ -x "$binary" ] || return 1
    mode=$(stat -c %a "$binary") || return 1
    (((8#$mode & 0222) == 0)) || return 1
    [[ "$AGENTRUN_CLOUD_HYPERVISOR_SHA256" =~ ^[0-9a-f]{64}$ ]] || return 1
    [ "$(sha256 "$binary")" = "$AGENTRUN_CLOUD_HYPERVISOR_SHA256" ] || return 1
    published=$binary
}

if read_record; then
    say "Cloud Hypervisor of source $source_digest is published: $published"
    echo "$published"
    exit 0
fi
[ "$no_build" = 0 ] || fail "Cloud Hypervisor of source $source_digest is not published in $install_dir"

command -v docker >/dev/null || fail "docker is required to build Cloud Hypervisor"
command -v git >/dev/null || fail "git is required to build Cloud Hypervisor"
command -v rustup >/dev/null || fail "rustup is required: the build mounts the workspace's pinned toolchain"

# The build environment: scripts/dev_cli.sh's image holds the toolchain upstream pins and the musl
# C compiler that ring and zstd-sys need. Pull first, falling back to a local image.
image_tag=$(sed -n 's/^CTR_IMAGE_TAG="\([^"]*\)"/\1/p' "$stage/scripts/dev_cli.sh" | head -1)
image_version=$(sed -n 's/^CTR_IMAGE_VERSION="\([^"]*\)"/\1/p' "$stage/scripts/dev_cli.sh" | head -1)
[ -n "$image_tag" ] && [ -n "$image_version" ] || fail "scripts/dev_cli.sh names no development container"
image=$image_tag:$image_version
if ! docker pull "$image" >&2; then
    docker image inspect "$image" >/dev/null 2>&1 || fail "cannot pull $image, and no local image holds it"
    say "warning: cannot pull $image; using the local image"
fi

# The host's pinned Rust toolchain is mounted in: the staged first-party crates compile with the
# workspace's pin while the upstream image supplies the musl C environment.
core_toolchain=$toolchain
core_sysroot=$(rustup run "$core_toolchain" rustc --print sysroot) \
    || fail "the host has no Rust toolchain $core_toolchain (rustup toolchain install $core_toolchain)"
[ -d "$core_sysroot/lib/rustlib/$arch-unknown-linux-musl/lib" ] \
    || fail "the toolchain $core_toolchain has no $arch-unknown-linux-musl target (rustup target add --toolchain $core_toolchain $arch-unknown-linux-musl)"

# Crates are fetched on the host first, outside the tree, by the host's default toolchain; both
# failures are warnings, because the build container may still reach the network.
registry=$source_dir/build/cargo_registry
git_registry=$source_dir/build/cargo_git_registry
mkdir -p "$registry" "$git_registry"
if command -v cargo >/dev/null 2>&1; then
    cargo_home=$(mktemp -d "$work/cargo-home.XXXXXX")
    ln -s "$registry" "$cargo_home/registry"
    ln -s "$git_registry" "$cargo_home/git"
    if ! (cd "$work" && CARGO_HOME=$cargo_home cargo fetch --locked --offline \
        --manifest-path "$stage/Cargo.toml") >&2; then
        say "the crates are not all on this host; fetching them"
        (cd "$work" && CARGO_HOME=$cargo_home CARGO_NET_GIT_FETCH_WITH_CLI=true CARGO_NET_RETRY=10 \
            cargo fetch --locked --manifest-path "$stage/Cargo.toml") >&2 \
            || say "warning: the host could not fetch the crates; the build container will try"
    fi
else
    say "warning: no cargo on this host; the build container fetches the crates"
fi

# Upstream's build script takes the version from `git describe` when it can, and an enclosing
# repository's tags would name another project: an empty repository describes nothing, so the
# version is the package's own.
git init --quiet "${stage}"

# The container's own cargo home belongs to its root, and this build runs as the caller: a cargo
# home inside the stage, filled from the checkout's registries.
mkdir -p "$stage/build/cargo-home"
cp -a "$registry" "$stage/build/cargo-home/registry"
cp -a "$git_registry" "$stage/build/cargo-home/git"

proxies=()
for name in http_proxy https_proxy no_proxy HTTP_PROXY HTTPS_PROXY NO_PROXY; do
    if [ -n "${!name:-}" ]; then
        proxies+=(--env "$name=${!name}")
    fi
done
jobs=()
if [ -n "${CARGO_BUILD_JOBS:-}" ]; then
    jobs=(--env "CARGO_BUILD_JOBS=$CARGO_BUILD_JOBS")
fi
rustflags=()
if [ "$arch" = aarch64 ]; then
    # As dev_cli.sh does for a static musl build.
    rustflags=(--env "RUSTFLAGS=-C link-args=-Wl,-Bstatic -C link-args=-lc")
fi

say "building Cloud Hypervisor of source $source_digest ($extra_version) in $image"
status=0
docker run --rm ${proxies[@]+"${proxies[@]}"} ${jobs[@]+"${jobs[@]}"} ${rustflags[@]+"${rustflags[@]}"} \
    --user "$(id -u):$(id -g)" \
    --workdir /cloud-hypervisor \
    --volume "${stage}:/cloud-hypervisor:z" \
    --volume "${work}/agentrun:/agentrun:ro,z" \
    --volume "${core_sysroot}:/agentrun-toolchain:ro" \
    --env AGENTRUN_BUILD_TOOLCHAIN=/agentrun-toolchain/bin \
    --env CARGO_HOME=/cloud-hypervisor/build/cargo-home \
    --env CH_EXTRA_VERSION="$extra_version" \
    --env CARGO_PROFILE_RELEASE_OPT_LEVEL="$OPT_LEVEL" \
    --env CARGO_PROFILE_RELEASE_STRIP="$STRIP" \
    --env AGENTRUN_BUILD_TARGET="$arch-unknown-linux-musl" \
    --env AGENTRUN_BUILD_FEATURES="$FEATURES" \
    "${image}" \
    bash -c 'export PATH="$AGENTRUN_BUILD_TOOLCHAIN:$PATH" &&
        rustc --version > build/toolchain &&
        cargo build --locked --release -p cloud-hypervisor --bin cloud-hypervisor \
            --features "$AGENTRUN_BUILD_FEATURES" --target "$AGENTRUN_BUILD_TARGET" --target-dir build/cargo_target' >&2 \
    || status=$?
[ "$status" = 0 ] || fail "the Cloud Hypervisor build failed (exit $status)"

# Qualification, before anything is published: the version names the extra version (a binary
# built without it is refused), and the help lists the options the node's driver passes.
built=$stage/build/cargo_target/$arch-unknown-linux-musl/release/cloud-hypervisor
[ -f "$built" ] && [ -x "$built" ] || fail "the build left no executable $built"
reported=$("$built" --version 2>/dev/null | head -1) || true
extra_pattern=${extra_version//./\\.}
[[ "$reported" =~ ^cloud-hypervisor\ v([0-9]+\.[0-9]+\.[0-9]+)-${extra_pattern}$ ]] \
    || fail "the built binary reports '$reported', not cloud-hypervisor v<X.Y.Z>-$extra_version"
release=${BASH_REMATCH[1]}
version=$release-$extra_version
help=$("$built" --help 2>&1 || true)
for option in 'memory_restore_mode=copy|ondemand|copyonwrite' 'resume=true|false' \
    '--guest-reset-action' 'exit-vmm'; do
    case "$help" in
        *"$option"*) ;;
        *) fail "the built binary's --help lists no $option, which the node's driver passes" ;;
    esac
done
build_toolchain=$(head -1 "$stage/build/toolchain" 2>/dev/null || true)
[ -n "$build_toolchain" ] || build_toolchain=unknown

# Publish by hard link, never by rename over a name in use.
binary_digest=$(sha256 "$built")
name=cloud-hypervisor-v$release-$arch-source-sha256-$source_digest-binary-sha256-$binary_digest
dest=$install_dir/$name
tmp=$(mktemp "$install_dir/.cloud-hypervisor.XXXXXX")
install -m 0555 "$built" "$tmp"
[ "$(sha256 "$tmp")" = "$binary_digest" ] || { rm -f "$tmp"; fail "the copy of the binary does not hash to $binary_digest"; }
matches_name() {
    [ -f "$1" ] && [ ! -L "$1" ] && [ "$(sha256 "$1")" = "$binary_digest" ]
}
if [ -e "$dest" ] || [ -L "$dest" ]; then
    matches_name "$dest" || { rm -f "$tmp"; fail "$dest exists and is not the binary its name says"; }
elif ! ln "$tmp" "$dest" 2>/dev/null; then
    matches_name "$dest" || { rm -f "$tmp"; fail "cannot publish $dest"; }
fi
rm -f "$tmp"

# The record is written last, 0444, and moved into place.
record_tmp=$(mktemp "$install_dir/.cloud-hypervisor-record.XXXXXX")
{
    printf 'AGENTRUN_CLOUD_HYPERVISOR=%q\n' "$dest"
    printf 'AGENTRUN_CLOUD_HYPERVISOR_VERSION=%q\n' "$version"
    printf 'AGENTRUN_CLOUD_HYPERVISOR_SHA256=%q\n' "$binary_digest"
    printf 'AGENTRUN_CLOUD_HYPERVISOR_SOURCE_SHA256=%q\n' "$source_digest"
    printf 'AGENTRUN_CLOUD_HYPERVISOR_TOOLCHAIN=%q\n' "$build_toolchain"
    printf 'AGENTRUN_CLOUD_HYPERVISOR_BUILD_IMAGE=%q\n' "$image"
    printf 'AGENTRUN_CLOUD_HYPERVISOR_UPSTREAM_COMMIT=%q\n' "$upstream_commit"
    printf 'AGENTRUN_CLOUD_HYPERVISOR_FEATURES=%q\n' "$FEATURES"
} >"$record_tmp"
chmod 0444 "$record_tmp"
mv -f "$record_tmp" "$record"

read_record || fail "the record just written does not verify: $record"
say "published Cloud Hypervisor $version of source $source_digest: $published"
echo "$published"
