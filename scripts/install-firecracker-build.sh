#!/usr/bin/env bash
# Builds Firecracker from the upstream subtree of a checkout and publishes it, read-only, under a
# name that carries the digest of the sources it was built from and the digest of its own bytes.
#
# usage: scripts/install-firecracker-build.sh [--install-dir DIR] [--source-dir DIR]
#          [--source-digest] [--no-build]
#
#   --install-dir DIR   where binaries and their records are published (default /var/lib/agentrun/vmm)
#   --source-dir DIR    another tree's upstream/firecracker (the base of an A/B run); that tree's own
#                       stage, patch series and toolchain pin are used
#   --source-digest     print the source digest and exit; needs neither Linux nor docker nor a build
#   --no-build          print the published binary of this exact source, or fail; never builds
#
# The source digest is the stage's digest (`scripts/upstream.py stage`: the subtree, its patch
# series and every first-party crate it links by path, each with the standalone manifest the stage
# writes) folded with the workspace's pinned toolchain. A record
# `firecracker-<arch>-source-sha256-<source>.env` decides whether a build is needed; the binary is
# published as `firecracker-v<version>-<arch>-source-sha256-<source>-binary-sha256-<binary>`.
#
# The path of the published binary is the only thing written to stdout; every message goes to
# stderr, so callers capture stdout as the path.
#
# Environment: CARGO_BUILD_JOBS bounds the build's parallelism (cargo's own default is every CPU);
# http_proxy, https_proxy, no_proxy and their upper-case forms pass into the build container;
# DEVCTR_IMAGE_TAG overrides the development container's tag.
set -euo pipefail
export LC_ALL=C

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
NAME=install-firecracker-build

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

# The tree: this checkout, or the one whose upstream/firecracker --source-dir names.
if [ -n "$source_dir" ]; then
    [ -d "$source_dir" ] || fail "--source-dir $source_dir is not a directory"
    source_dir=$(cd "$source_dir" && pwd)
    tree_root=$(cd "$source_dir/../.." && pwd)
    if [ "$(basename "$source_dir")" != firecracker ] \
        || [ "$(basename "$(dirname "$source_dir")")" != upstream ] \
        || [ ! -f "$tree_root/scripts/upstream.py" ]; then
        fail "$source_dir is not the upstream/firecracker of a tree with scripts/upstream.py"
    fi
else
    tree_root=$(cd "$here/.." && pwd)
    source_dir=$tree_root/upstream/firecracker
fi
[ -d "$source_dir" ] || fail "no Firecracker subtree at $source_dir"
[ -f "$tree_root/rust-toolchain.toml" ] || fail "$tree_root has no rust-toolchain.toml"
command -v python3 >/dev/null || fail "python3 is required"

work=$(mktemp -d "${TMPDIR:-/tmp}/agentrun-firecracker-build.XXXXXX")
cleanup() {
    if [ -d "$work" ]; then
        chmod -R u+w "$work" 2>/dev/null || true
        rm -rf "$work"
    fi
}
trap cleanup EXIT

# Stage, then digest: the digest covers every file staged, and nothing a build writes.
stage_log=$(python3 -I "$tree_root/scripts/upstream.py" stage firecracker "$work" 2>&1) \
    || { printf '%s\n' "$stage_log" >&2; fail "the stage of $source_dir failed"; }
printf '%s\n' "$stage_log" >&2
stage_digest=$(printf '%s\n' "$stage_log" | sed -n 's/.*sources sha256 \([0-9a-f]\{64\}\).*/\1/p' | tail -1)
[[ "$stage_digest" =~ ^[0-9a-f]{64}$ ]] || fail "the stage reported no sources digest"
stage=$work/firecracker
[ -d "$stage" ] || fail "the stage holds no firecracker tree"

# The staged crates are the workspace's, written for its pinned toolchain: the pin is a build input.
toolchain=$(python3 -I - "$tree_root/rust-toolchain.toml" <<'PY'
import sys
import tomllib

with open(sys.argv[1], "rb") as handle:
    print(tomllib.load(handle)["toolchain"]["channel"])
PY
) || fail "cannot read toolchain.channel from $tree_root/rust-toolchain.toml"
[ -n "$toolchain" ] || fail "$tree_root/rust-toolchain.toml pins no toolchain channel"
source_digest=$(fold "$stage_digest" toolchain "$toolchain")

if [ "$digest_only" = 1 ]; then
    echo "$source_digest"
    exit 0
fi

# Everything below runs on Linux only.
[ "$(uname -s)" = Linux ] || fail "Firecracker is built and published on Linux only"
arch=$(uname -m)
case "$arch" in
    x86_64 | aarch64) ;;
    arm64) arch=aarch64 ;;
    *) fail "no Firecracker build for $arch" ;;
esac
command -v flock >/dev/null || fail "flock is required"

if [ "$no_build" = 1 ]; then
    [ -d "$install_dir" ] || fail "Firecracker of source $source_digest is not published: no $install_dir"
else
    mkdir -p "$install_dir"
fi
install_dir=$(cd "$install_dir" && pwd)
record=$install_dir/firecracker-$arch-source-sha256-$source_digest.env

# One lock per digest; a reader that cannot open it (a read-only directory) reads without it.
lock=$install_dir/.firecracker-$arch-source-sha256-$source_digest.lock
if [ "$no_build" = 1 ]; then
    if { exec 9>>"$lock"; } 2>/dev/null; then flock 9; fi
else
    exec 9>"$lock"
    flock 9
fi

# read_record: whether the record names a published binary of exactly this source.
published=
read_record() {
    local AGENTRUN_FIRECRACKER='' AGENTRUN_FIRECRACKER_VERSION='' AGENTRUN_FIRECRACKER_SHA256=''
    local AGENTRUN_FIRECRACKER_SOURCE_SHA256='' AGENTRUN_FIRECRACKER_TOOLCHAIN=''
    local AGENTRUN_FIRECRACKER_BUILD_IMAGE='' mode binary
    [ -f "$record" ] && [ ! -L "$record" ] || return 1
    mode=$(stat -c %a "$record") || return 1
    (((8#$mode & 0222) == 0)) || return 1
    # shellcheck disable=SC1090
    . "$record" || return 1
    [ "$AGENTRUN_FIRECRACKER_SOURCE_SHA256" = "$source_digest" ] || return 1
    binary=$AGENTRUN_FIRECRACKER
    [ -n "$binary" ] && [ -f "$binary" ] && [ ! -L "$binary" ] && [ -x "$binary" ] || return 1
    mode=$(stat -c %a "$binary") || return 1
    (((8#$mode & 0222) == 0)) || return 1
    [[ "$AGENTRUN_FIRECRACKER_SHA256" =~ ^[0-9a-f]{64}$ ]] || return 1
    [ "$(sha256 "$binary")" = "$AGENTRUN_FIRECRACKER_SHA256" ] || return 1
    published=$binary
}

if read_record; then
    say "Firecracker of source $source_digest is published: $published"
    echo "$published"
    exit 0
fi
[ "$no_build" = 0 ] || fail "Firecracker of source $source_digest is not published in $install_dir"

command -v docker >/dev/null || fail "docker is required to build Firecracker"
command -v git >/dev/null || fail "git is required to build Firecracker"

# Upstream builds its release binaries in its own development container, the one tools/devtool
# names, so an update of the subtree moves the build environment with the source.
image_root=$(sed -n 's/^DEVCTR_IMAGE_NO_TAG="\([^"]*\)"/\1/p' "$stage/tools/devtool" | head -1)
image_tag=${DEVCTR_IMAGE_TAG:-$(sed -n 's/^DEVCTR_IMAGE_TAG=.*:-\([^}]*\)}$/\1/p' "$stage/tools/devtool" | head -1)}
[ -n "$image_root" ] && [ -n "$image_tag" ] || fail "tools/devtool names no development container"
image=$image_root:$image_tag
if ! docker image inspect "$image" >/dev/null 2>&1; then
    say "pulling $image"
    docker pull "$image" >&2 || fail "cannot pull $image"
fi

# Crates are fetched on the host first: a test machine's container often has no route to the
# crates' hosts while the machine itself does. The fetch runs outside the tree, so the host's
# default toolchain fetches rather than the one the tree pins. Both failures are warnings: the
# build container may still reach the network.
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

# Upstream's build tooling reads VCS state: the stage becomes a repository of one commit.
git -C "$stage" init --quiet
git -C "$stage" add -f .
git -C "$stage" -c user.name=AgentRun -c user.email=agentrun@invalid -c commit.gpgsign=false \
    commit --quiet -m "AgentRun Firecracker build source $source_digest"
mkdir -p "$stage/build"
cp -a "$registry" "$stage/build/cargo_registry"
cp -a "$git_registry" "$stage/build/cargo_git_registry"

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

# `tools/devtool -y build --release`'s container and command, with one more volume: the tree
# names its first-party crates by a path into ../agentrun/, and devtool mounts only the tree.
say "building Firecracker of source $source_digest in $image"
status=0
docker run --rm ${proxies[@]+"${proxies[@]}"} ${jobs[@]+"${jobs[@]}"} \
    --privileged --workdir /firecracker \
    --volume /dev:/dev \
    --volume "${stage}:/firecracker:z" \
    --volume "${stage}/build/cargo_registry:/usr/local/rust/registry:z" \
    --volume "${stage}/build/cargo_git_registry:/usr/local/rust/git:z" \
    --volume "${work}/agentrun:/agentrun:ro,z" \
    --tmpfs /srv:exec,dev,size=32G --volume /boot:/boot \
    --env PYTHONDONTWRITEBYTECODE=1 "${image}" \
    bash -c 'rustc --version > build/toolchain && ./tools/release.sh --libc musl --profile release' >&2 \
    || status=$?
# As devtool's fix_perms does: the container ran as root.
docker run --rm --volume "${stage}:/firecracker:z" "${image}" \
    chown -f -R "$(id -u):$(id -g)" /firecracker/build >/dev/null 2>&1 || true
[ "$status" = 0 ] || fail "the Firecracker build failed (exit $status)"

# Qualification, before anything is published.
built=$stage/build/cargo_target/$arch-unknown-linux-musl/release/firecracker
[ -f "$built" ] && [ -x "$built" ] || fail "the build left no executable $built"
version=$("$built" --version 2>/dev/null | head -1 | sed -n 's/^Firecracker v\([^ ]*\).*/\1/p') || true
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] \
    || fail "the built binary reports no Firecracker version (got '${version}')"
major=${version%%.*}
minor=${version#*.}
minor=${minor%%.*}
if ! { [ "$major" -gt 1 ] || { [ "$major" -eq 1 ] && [ "$minor" -ge 17 ]; }; }; then
    fail "Firecracker $version is older than v1.17.0, which AgentRun requires"
fi
help=$("$built" --help 2>&1 || true)
case "$help" in
    *--direct-io-block-devices*) ;;
    *) fail "the built binary's --help lists no --direct-io-block-devices: the direct-I/O patch is not in" ;;
esac
build_toolchain=$(head -1 "$stage/build/toolchain" 2>/dev/null || true)
[ -n "$build_toolchain" ] || build_toolchain=unknown

# Publish by hard link, never by rename over a name in use.
binary_digest=$(sha256 "$built")
name=firecracker-v$version-$arch-source-sha256-$source_digest-binary-sha256-$binary_digest
dest=$install_dir/$name
tmp=$(mktemp "$install_dir/.firecracker.XXXXXX")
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

# The record is written last, 0444, and moved into place: a record that exists always names a
# binary that is already there.
record_tmp=$(mktemp "$install_dir/.firecracker-record.XXXXXX")
{
    printf 'AGENTRUN_FIRECRACKER=%q\n' "$dest"
    printf 'AGENTRUN_FIRECRACKER_VERSION=%q\n' "$version"
    printf 'AGENTRUN_FIRECRACKER_SHA256=%q\n' "$binary_digest"
    printf 'AGENTRUN_FIRECRACKER_SOURCE_SHA256=%q\n' "$source_digest"
    printf 'AGENTRUN_FIRECRACKER_TOOLCHAIN=%q\n' "$build_toolchain"
    printf 'AGENTRUN_FIRECRACKER_BUILD_IMAGE=%q\n' "$image"
} >"$record_tmp"
chmod 0444 "$record_tmp"
mv -f "$record_tmp" "$record"

read_record || fail "the record just written does not verify: $record"
say "published Firecracker $version of source $source_digest: $published"
echo "$published"
