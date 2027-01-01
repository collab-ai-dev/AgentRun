#!/usr/bin/env bash
# Prepares one immutable Firecracker/kernel pair on this host and prints the path of a
# content-addressed runtime profile that names it, with every value a drill needs to find its node.
#
# usage: scripts/prepare-agentrun-runtime.sh --firecracker-install-dir DIR --kernel-version 6.18
#          --kernel-tag TAG --kernel-commit SHA --kernel-install-dir DIR --runtime-dir DIR
#          [--kernel-source-dir DIR] [--work-dir DIR] [--node-config FILE]
#          [--tools IMAGE] [--rootfs IMAGE] [--busybox FILE] [--probe-v4 HOST:PORT]
#          [--probe-v6 [ADDR]:PORT] [--dns-resolver ADDR:PORT] [--scratch DIR] [--config FILE]
#          [--data-dir DIR] [--artifact-root DIR] [--endpoint URL] [--template NAME]
#          [--admin-token-file FILE] [--control-token-file FILE] [--tenant-token-file FILE]
#          [--firecracker-only]
#
# On a PVM host (the kernel's KVM is kvm_pvm) no guest kernel of hardware KVM starts, so there the
# kernel is the PVM recipe's, at the pin of scripts/guest/pvm-source.sh: --kernel-version,
# --kernel-tag and --kernel-commit are left out, and no Cloud Hypervisor kernel is prepared.
#
# Firecracker comes from scripts/install-firecracker-build.sh (built only if this source is not
# published). The kernel is the Firecracker recipe of this host's architecture, and beside it the
# Cloud Hypervisor recipe's kernel of the same pin, which the cloudhv drills boot (left out with
# --firecracker-only): for each, its recipe digest first, then the published kernel re-verified,
# and only if that fails a build, on a clone of its own at the pin (the build patches its source and reverts it, so it never touches the checkout
# --kernel-source-dir names). Without --kernel-source-dir the pinned tag is cloned from the
# Amazon Linux kernel repository. Where the host lacks a kernel build tool the build runs in the
# Firecracker development container.
#
# The pair is then qualified again, independently of the installers, and the profile (the pair's
# names and digests, then the values above, each `printf %q`-quoted) is published read-only as
# <runtime-dir>/agentrun-runtime-sha256-<digest>.env. With --node-config the node file is moved
# onto the same pair, through the acceptance library.
set -euo pipefail
export LC_ALL=C

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
tree_root=$(cd "$here/.." && pwd)
NAME=prepare-agentrun-runtime
KERNEL_REPOSITORY=https://github.com/amazonlinux/linux
BUILD_TOOLS="awk bc bison flex gcc git make objcopy openssl pahole perl"
EROFS_OPTIONS="CONFIG_EROFS_FS=y CONFIG_EROFS_FS_XATTR=y CONFIG_EROFS_FS_POSIX_ACL=y
CONFIG_EROFS_FS_SECURITY=y CONFIG_EROFS_FS_ZIP=y CONFIG_EROFS_FS_ZIP_LZMA=y
CONFIG_EROFS_FS_ZIP_DEFLATE=y"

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
    sha256sum "$1" | cut -d' ' -f1
}

mode_of() {
    stat -c %a "$1"
}

fc_dir=
kernel_version=
kernel_tag=
kernel_commit=
kernel_dir=
runtime_dir=
kernel_source=
work_dir=
node_config=
AGENTRUN_TOOLS=
AGENTRUN_ROOTFS=
AGENTRUN_BUSYBOX=
AGENTRUN_PROBE_V4=
AGENTRUN_PROBE_V6=
AGENTRUN_DNS_RESOLVER=
AGENTRUN_SCRATCH=
AGENTRUN_CONFIG=
AGENTRUN_DATA_DIR=
AGENTRUN_ARTIFACT_ROOT=
AGENTRUN_ENDPOINT=
AGENTRUN_TEMPLATE=
AGENTRUN_ADMIN_TOKEN_FILE=
AGENTRUN_CONTROL_TOKEN_FILE=
AGENTRUN_TENANT_TOKEN_FILE=
cloud_hv=1
pvm=0
[ ! -d /sys/module/kvm_pvm ] || pvm=1
while [ $# -gt 0 ]; do
    if [ "$1" = --firecracker-only ]; then
        cloud_hv=0
        shift
        continue
    fi
    [ $# -ge 2 ] || usage
    case "$1" in
        --firecracker-install-dir) fc_dir=$2 ;;
        --kernel-version) kernel_version=$2 ;;
        --kernel-tag) kernel_tag=$2 ;;
        --kernel-commit) kernel_commit=$2 ;;
        --kernel-install-dir) kernel_dir=$2 ;;
        --runtime-dir) runtime_dir=$2 ;;
        --kernel-source-dir) kernel_source=$2 ;;
        --work-dir) work_dir=$2 ;;
        --node-config) node_config=$2 ;;
        --tools) AGENTRUN_TOOLS=$2 ;;
        --rootfs) AGENTRUN_ROOTFS=$2 ;;
        --busybox) AGENTRUN_BUSYBOX=$2 ;;
        --probe-v4) AGENTRUN_PROBE_V4=$2 ;;
        --probe-v6) AGENTRUN_PROBE_V6=$2 ;;
        --dns-resolver) AGENTRUN_DNS_RESOLVER=$2 ;;
        --scratch) AGENTRUN_SCRATCH=$2 ;;
        --config) AGENTRUN_CONFIG=$2 ;;
        --data-dir) AGENTRUN_DATA_DIR=$2 ;;
        --artifact-root) AGENTRUN_ARTIFACT_ROOT=$2 ;;
        --endpoint) AGENTRUN_ENDPOINT=$2 ;;
        --template) AGENTRUN_TEMPLATE=$2 ;;
        --admin-token-file) AGENTRUN_ADMIN_TOKEN_FILE=$2 ;;
        --control-token-file) AGENTRUN_CONTROL_TOKEN_FILE=$2 ;;
        --tenant-token-file) AGENTRUN_TENANT_TOKEN_FILE=$2 ;;
        *) say "unknown argument $1"; usage ;;
    esac
    shift 2
done
if [ "$pvm" = 1 ]; then
    [ -z "$kernel_version$kernel_tag$kernel_commit" ] \
        || fail "this is a PVM host: its guests boot the pinned PVM kernel only, so leave out --kernel-version, --kernel-tag and --kernel-commit"
    # shellcheck source=guest/pvm-source.sh
    . "$here/guest/pvm-source.sh"
    kernel_version=$PVM_VERSION
    kernel_tag=$PVM_URL#$PVM_BRANCH
    kernel_commit=$PVM_COMMIT
    cloud_hv=0
fi
[ -n "$fc_dir" ] && [ -n "$kernel_version" ] && [ -n "$kernel_tag" ] && [ -n "$kernel_commit" ] \
    && [ -n "$kernel_dir" ] && [ -n "$runtime_dir" ] || usage
[ "$pvm" = 1 ] || [ "$kernel_version" = 6.18 ] \
    || fail "--kernel-version must be 6.18, the Firecracker configuration line"
[[ "$kernel_commit" =~ ^[0-9a-f]{40}$ ]] || fail "--kernel-commit takes 40 hex digits, not $kernel_commit"
[ "$(uname -s)" = Linux ] || fail "the runtime is prepared on Linux only"
arch=$(uname -m)
case "$arch" in
    x86_64 | aarch64) ;;
    *) fail "no Firecracker recipe for $arch" ;;
esac
recipe=firecracker-$arch
if [ "$pvm" = 1 ]; then
    [ "$arch" = x86_64 ] || fail "no PVM recipe for $arch"
    recipe=pvm-x86_64
fi

mkdir -p "$kernel_dir" "$runtime_dir"
kernel_dir=$(cd "$kernel_dir" && pwd)
runtime_dir=$(cd "$runtime_dir" && pwd)
work=$(mktemp -d "${work_dir:-${TMPDIR:-/tmp}}/agentrun-runtime.XXXXXX")
cleanup() {
    rm -rf "$work"
}
trap cleanup EXIT

# Firecracker: the binary of this source, and the digest its name must carry.
firecracker=$("$here/install-firecracker-build.sh" --install-dir "$fc_dir") \
    || fail "install-firecracker-build.sh did not give a Firecracker of this source"
fc_source=$("$here/install-firecracker-build.sh" --source-digest) || fail "cannot compute the Firecracker source digest"

# The kernels: each recipe's digest, then its published kernel; a build only if that fails. The
# Firecracker recipe is the pair's; the Cloud Hypervisor recipe of the same pin is what the cloudhv
# drills boot, published beside it.
pins=(--source-tag "$kernel_tag" --source-commit "$kernel_commit" --version "$kernel_version")
[ "$pvm" = 0 ] || pins=(--source-commit "$kernel_commit" --version "$kernel_version")
clone=
clone_source() {
    [ -z "$clone" ] || return 0
    clone=$work/linux
    if [ "$pvm" = 1 ]; then
        if [ -n "$kernel_source" ]; then
            git clone --quiet --no-checkout --no-local "$kernel_source" "$clone" \
                || fail "cannot clone $kernel_source"
            git -C "$clone" -c advice.detachedHead=false checkout --quiet --detach "$kernel_commit" \
                || fail "$kernel_source does not contain $kernel_commit"
        else
            fetch_pvm_source "$clone" || fail "cannot fetch $kernel_commit from $PVM_URL"
        fi
        return 0
    fi
    if [ -n "$kernel_source" ]; then
        git clone --quiet --no-checkout --no-local "$kernel_source" "$clone" \
            || fail "cannot clone $kernel_source"
    else
        git clone --quiet --no-checkout --depth 1 --filter=blob:none --branch "$kernel_tag" \
            "$KERNEL_REPOSITORY" "$clone" || fail "cannot clone $kernel_tag from $KERNEL_REPOSITORY"
    fi
    git -C "$clone" cat-file -e "$kernel_commit^{commit}" 2>/dev/null \
        || fail "the clone does not contain $kernel_commit"
    tagged=$(git -C "$clone" rev-parse "refs/tags/$kernel_tag^{commit}" 2>/dev/null) \
        || fail "the clone has no tag $kernel_tag"
    [ "$tagged" = "$kernel_commit" ] || fail "$kernel_tag is $tagged, not $kernel_commit"
    git -C "$clone" -c advice.detachedHead=false checkout --quiet --detach "$kernel_commit"
}

# published_kernel <recipe>: the published kernel of the recipe at the pin, into $published (and
# its recipe digest into $published_recipe), built where none is published.
published_kernel() {
    local recipe=$1 build_args missing tool image_root image_tag image
    published_recipe=$("$here/guest/build-kernel.sh" --recipe "$recipe" "${pins[@]}" --recipe-digest) \
        || fail "cannot compute the recipe digest of $recipe at $kernel_tag"
    if published=$("$here/guest/build-kernel.sh" --recipe "$recipe" "${pins[@]}" --out "$kernel_dir" --no-build 2>"$work/no-build.log"); then
        return 0
    fi
    say "no kernel of recipe $recipe ($published_recipe) is published: $(tail -n 1 "$work/no-build.log")"
    clone_source
    build_args=(--recipe "$recipe" --source "$clone" --out "$kernel_dir" --build-dir "$work/build-$recipe" "${pins[@]}")
    missing=
    for tool in $BUILD_TOOLS; do
        command -v "$tool" >/dev/null 2>&1 || missing="$missing $tool"
    done
    if [ -z "$missing" ]; then
        "$here/guest/build-kernel.sh" "${build_args[@]}" >&2 || fail "the $recipe kernel build failed"
    else
        # The host lacks$missing: build in the Firecracker development container, given the host
        # network, cleared proxies, the workspace read-only and the kernel and work directories.
        say "the host lacks$missing; building the $recipe kernel in the Firecracker development container"
        command -v docker >/dev/null || fail "the host lacks$missing and has no docker"
        image_root=$(sed -n 's/^DEVCTR_IMAGE_NO_TAG="\([^"]*\)"/\1/p' "$tree_root/upstream/firecracker/tools/devtool" | head -1)
        image_tag=$(sed -n 's/^DEVCTR_IMAGE_TAG=.*:-\([^}]*\)}$/\1/p' "$tree_root/upstream/firecracker/tools/devtool" | head -1)
        [ -n "$image_root" ] && [ -n "$image_tag" ] || fail "tools/devtool names no development container"
        image=$image_root:$image_tag
        docker image inspect "$image" >/dev/null 2>&1 || docker pull "$image" >&2 || fail "cannot pull $image"
        # The clone is the caller's and the container runs as its root; what the build wrote under
        # the kernel and work directories is given back to the caller, built or not, so the caller
        # can remove its build tree and publish the next recipe beside it.
        docker run --rm --network host \
            --env http_proxy= --env https_proxy= --env no_proxy= \
            --env HTTP_PROXY= --env HTTPS_PROXY= --env NO_PROXY= \
            --env OWNER="$(id -u):$(id -g)" --env KERNEL_DIR="$kernel_dir" --env WORK="$work" \
            --volume "$tree_root:$tree_root:ro" \
            --volume "$kernel_dir:$kernel_dir:rw" \
            --volume "$work:$work:rw" \
            --workdir "$tree_root" "$image" \
            bash -c 'set -e
                export DEBIAN_FRONTEND=noninteractive
                apt-get update -q >&2
                apt-get install -y -q bc flex bison gcc make libelf-dev libssl-dev dwarves >&2
                git config --global --add safe.directory "*"
                status=0
                "$@" || status=$?
                chown -R "$OWNER" "$KERNEL_DIR" "$WORK"
                exit "$status"' kernel-build "$here/guest/build-kernel.sh" "${build_args[@]}" >&2 \
            || fail "the $recipe kernel build in $image failed"
    fi
    rm -rf "$work/build-$recipe"
    published=$("$here/guest/build-kernel.sh" --recipe "$recipe" "${pins[@]}" --out "$kernel_dir" --no-build) \
        || fail "the $recipe kernel just built does not verify"
}

published_kernel "$recipe"
kernel=$published
kernel_recipe=$published_recipe
cloud_hv_kernel=
cloud_hv_recipe=
if [ "$cloud_hv" = 1 ]; then
    published_kernel "cloud-hypervisor-$arch"
    cloud_hv_kernel=$published
    cloud_hv_recipe=$published_recipe
fi
[ -z "$clone" ] || rm -rf "$clone"

# Qualify the pair again, independently of the installers.
[ -f "$firecracker" ] && [ ! -L "$firecracker" ] && [ -x "$firecracker" ] || fail "$firecracker is not an executable regular file"
case "$(basename "$firecracker")" in
    *-source-sha256-"$fc_source"-binary-sha256-*) ;;
    *) fail "$firecracker does not carry this tree's source digest $fc_source" ;;
esac
fc_sha256=$(sha256 "$firecracker")
case "$(basename "$firecracker")" in
    *-binary-sha256-"$fc_sha256") ;;
    *) fail "$firecracker does not hash to the digest its name carries" ;;
esac
fc_version=$("$firecracker" --version 2>/dev/null | head -1 | sed -n 's/^Firecracker v\([^ ]*\).*/\1/p') || true
[[ "$fc_version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] || fail "$firecracker reports no version"
major=${fc_version%%.*}
minor=${fc_version#*.}
minor=${minor%%.*}
{ [ "$major" -gt 1 ] || { [ "$major" -eq 1 ] && [ "$minor" -ge 17 ]; }; } \
    || fail "Firecracker $fc_version is older than v1.17.0"
case "$("$firecracker" --help 2>&1 || true)" in
    *--direct-io-block-devices*) ;;
    *) fail "$firecracker lists no --direct-io-block-devices: the direct-I/O patch is not in" ;;
esac

command -v strings >/dev/null || fail "strings is required to read the kernel's release"
kernel_release=$(strings "$kernel" | sed -n 's/^Linux version \([^ ]*\).*/\1/p' | head -1)
case "$kernel_release" in
    "$kernel_version" | "$kernel_version".*) ;;
    *) fail "$kernel is release '${kernel_release}', not of the $kernel_version line" ;;
esac
for option in $EROFS_OPTIONS; do
    grep -qxF "$option" "$kernel.config" || fail "$kernel.config does not set $option"
done
[ "$(cat "$kernel.source-tag")" = "$kernel_tag" ] || fail "$kernel.source-tag does not hold $kernel_tag"
for file in "$kernel" "$kernel.config" "$kernel.source-tag" "$kernel.source-commit"; do
    [ -f "$file" ] && [ ! -L "$file" ] || fail "$file is not a regular file"
    (((8#$(mode_of "$file") & 0222) == 0)) || fail "$file has a write bit"
done
kernel_sha256=$(sha256 "$kernel")
kernel_commit_published=$(cat "$kernel.source-commit")
[ "$kernel_commit_published" = "$kernel_commit" ] || fail "$kernel.source-commit does not hold $kernel_commit"

# The Cloud Hypervisor recipe's kernel, qualified as the pair's is.
cloud_hv_sha256=
if [ -n "$cloud_hv_kernel" ]; then
    case "$(strings "$cloud_hv_kernel" | sed -n 's/^Linux version \([^ ]*\).*/\1/p' | head -1)" in
        6.18 | 6.18.*) ;;
        *) fail "$cloud_hv_kernel is not of the 6.18 line" ;;
    esac
    for option in $EROFS_OPTIONS; do
        grep -qxF "$option" "$cloud_hv_kernel.config" || fail "$cloud_hv_kernel.config does not set $option"
    done
    [ "$(cat "$cloud_hv_kernel.source-tag")" = "$kernel_tag" ] || fail "$cloud_hv_kernel.source-tag does not hold $kernel_tag"
    [ "$(cat "$cloud_hv_kernel.source-commit")" = "$kernel_commit" ] || fail "$cloud_hv_kernel.source-commit does not hold $kernel_commit"
    for file in "$cloud_hv_kernel" "$cloud_hv_kernel.config" "$cloud_hv_kernel.source-tag" "$cloud_hv_kernel.source-commit"; do
        [ -f "$file" ] && [ ! -L "$file" ] || fail "$file is not a regular file"
        (((8#$(mode_of "$file") & 0222) == 0)) || fail "$file has a write bit"
    done
    cloud_hv_sha256=$(sha256 "$cloud_hv_kernel")
fi

# The profile: written to a temporary, digested, and linked under its digest, read-only.
AGENTRUN_FIRECRACKER=$firecracker
AGENTRUN_FIRECRACKER_SHA256=$fc_sha256
AGENTRUN_FIRECRACKER_SOURCE_SHA256=$fc_source
AGENTRUN_KERNEL=$kernel
AGENTRUN_KERNEL_SHA256=$kernel_sha256
AGENTRUN_KERNEL_VERSION=$kernel_version
AGENTRUN_KERNEL_RELEASE=$kernel_release
AGENTRUN_KERNEL_SOURCE_TAG=$kernel_tag
AGENTRUN_KERNEL_SOURCE_COMMIT=$kernel_commit
AGENTRUN_KERNEL_RECIPE_SHA256=$kernel_recipe
AGENTRUN_CLOUD_HYPERVISOR_KERNEL=$cloud_hv_kernel
AGENTRUN_CLOUD_HYPERVISOR_KERNEL_SHA256=$cloud_hv_sha256
AGENTRUN_CLOUD_HYPERVISOR_KERNEL_RECIPE_SHA256=$cloud_hv_recipe
keys="AGENTRUN_FIRECRACKER AGENTRUN_FIRECRACKER_SHA256 AGENTRUN_FIRECRACKER_SOURCE_SHA256
AGENTRUN_KERNEL AGENTRUN_KERNEL_SHA256 AGENTRUN_KERNEL_VERSION AGENTRUN_KERNEL_RELEASE
AGENTRUN_KERNEL_SOURCE_TAG AGENTRUN_KERNEL_SOURCE_COMMIT AGENTRUN_KERNEL_RECIPE_SHA256
AGENTRUN_CLOUD_HYPERVISOR_KERNEL AGENTRUN_CLOUD_HYPERVISOR_KERNEL_SHA256
AGENTRUN_CLOUD_HYPERVISOR_KERNEL_RECIPE_SHA256
AGENTRUN_TOOLS AGENTRUN_ROOTFS AGENTRUN_BUSYBOX AGENTRUN_PROBE_V4 AGENTRUN_PROBE_V6
AGENTRUN_DNS_RESOLVER AGENTRUN_SCRATCH AGENTRUN_CONFIG AGENTRUN_DATA_DIR AGENTRUN_ARTIFACT_ROOT
AGENTRUN_ENDPOINT AGENTRUN_TEMPLATE AGENTRUN_ADMIN_TOKEN_FILE AGENTRUN_CONTROL_TOKEN_FILE
AGENTRUN_TENANT_TOKEN_FILE"
profile_tmp=$(mktemp "$runtime_dir/.agentrun-runtime.XXXXXX")
for key in $keys; do
    printf '%s=%q\n' "$key" "${!key}"
done >"$profile_tmp"
chmod 0444 "$profile_tmp"
profile=$runtime_dir/agentrun-runtime-sha256-$(sha256 "$profile_tmp").env
if [ -e "$profile" ] || [ -L "$profile" ]; then
    [ -f "$profile" ] && [ ! -L "$profile" ] && cmp -s "$profile_tmp" "$profile" \
        || { rm -f "$profile_tmp"; fail "$profile exists with other bytes"; }
elif ! ln "$profile_tmp" "$profile" 2>/dev/null; then
    cmp -s "$profile_tmp" "$profile" || { rm -f "$profile_tmp"; fail "cannot publish $profile"; }
fi
rm -f "$profile_tmp"
[ "$(mode_of "$profile")" = 444 ] || fail "$profile is not mode 0444"

# A long-running node is kept on the same immutable pair as the drills: its file is rewritten
# through the library, and moved over the original only if it differs.
if [ -n "$node_config" ]; then
    [ -f "$node_config" ] || fail "--node-config $node_config is not a file"
    edited=$(mktemp "$(dirname "$node_config")/.$(basename "$node_config").XXXXXX")
    cp -p "$node_config" "$edited"
    set +e
    export ACC_SUMMARY=/dev/null
    # shellcheck source=acceptance-lib.sh
    . "$here/acceptance-lib.sh" || fail "cannot source the acceptance library"
    acc_require_agentrun_runtime "$firecracker" "$kernel" || fail "the pair does not qualify"
    acc_toml_set "$edited" vmm.firecracker binary "\"${ACC_FIRECRACKER:-$firecracker}\"" \
        || { rm -f "$edited"; fail "cannot set vmm.firecracker binary in $node_config"; }
    acc_toml_set "$edited" vmm.firecracker kernel "\"${ACC_KERNEL:-$kernel}\"" \
        || { rm -f "$edited"; fail "cannot set vmm.firecracker kernel in $node_config"; }
    acc_require_agentrun_config "$edited" || { rm -f "$edited"; fail "$node_config does not name the pair"; }
    set -e
    if cmp -s "$edited" "$node_config"; then
        rm -f "$edited"
        say "$node_config already names the pair"
    else
        mv -f "$edited" "$node_config"
        say "$node_config now names $firecracker and $kernel"
    fi
fi

say "Firecracker $fc_version ($fc_source), kernel $kernel_release ($kernel_recipe)${cloud_hv_kernel:+, Cloud Hypervisor kernel $cloud_hv_kernel ($cloud_hv_recipe)}"
echo "$profile"
