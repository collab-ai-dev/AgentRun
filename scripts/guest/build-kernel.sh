#!/usr/bin/env bash
# Builds the guest kernel of one recipe and its attestation, and publishes it read-only under a
# name that carries the digest of the recipe's inputs and of its own bytes.
#
#   scripts/guest/build-kernel.sh --recipe <recipe> --source <linux tree> --out <dir> [options]
#   scripts/guest/build-kernel.sh --recipe pvm-x86_64 --out <dir> [options]
#   scripts/guest/build-kernel.sh --recipe <recipe> [pin options] --recipe-digest
#   scripts/guest/build-kernel.sh --recipe <recipe> [pin options] --out <dir> --no-build
#
# Inputs, in order: the source (a git work tree at the recipe's pinned tag and commit, with no
# local changes), the recipe's patches from upstream/patches/linux (applied for the build and
# reverted after it), Firecracker's CI base configuration from the pinned Firecracker tree
# (microvm-kernel-ci-<arch>-<version>.config, then ci.config, then nvme.config), the recipe's
# fragment from scripts/guest/kernel, `make olddefconfig`, the configuration check, and the
# targets of the architecture (`vmlinux bzImage` on x86_64, `Image` on aarch64).
# The PVM recipe takes a tree of its own at its own pin (scripts/guest/pvm-source.sh); without
# --source it fetches that commit once into <out>/pvm-x86_64.source.
#
# Output in <out>/<recipe>/: each kernel with its attestation `<kernel>.manifest` (schema_version,
# kernel_sha256, kernel_release, recipe_sha256, config_sha256, switcher_revision, and virt: the
# kind of node it boots on, `pvm` for the PVM recipe and `hardware` for any other), `config` (the
# resolved configuration), `inputs` (the recipe's inputs, whose digest is recipe_sha256) and
# `build-record` (compiler, source and time; informational). Then the publication, under one lock
# per recipe digest, never replacing other bytes:
#
#   <kernel>-<release>-<arch>-recipe-sha256-<recipe>-binary-sha256-<binary>   each kernel, 0444
#     ...<first>.config .source-tag .source-commit    beside the first kernel (vmlinux, or Image)
#     ...<each>.manifest                              the attestation of each
#   SHA256SUMS-<recipe sha256>-<first kernel's sha256>
#   kernel-<arch>-recipe-sha256-<recipe>.env          the record --no-build reads, published last
#
# The recipe's inputs list only what can change the kernel's bytes, so a change of this script's
# checks or of its publication rebuilds nothing.
#
# Two modes take no source at all, so a drill or a runner can ask about a kernel without a
# compiler (they also run on macOS): --recipe-digest prints the recipe's digest; --no-build
# re-verifies the published record, its files' modes and contents, the published configuration
# and the kernel's digest, and only then prints the published kernel's path. Without a source the
# tag, commit and line come from the recipe's pins, or, for another tag, from --source-commit and
# --version, which that case requires. With a source they come from the work tree, and the flags
# must agree with it.
#
# Recipes: firecracker-aarch64, cloud-hypervisor-aarch64, firecracker-x86_64,
# cloud-hypervisor-x86_64, android-x86_64 (6.18 only), pvm-x86_64 (the PVM tree, 6.12).
#
# The series file lists patch file names in apply order. A comment line `# recipe: <tag>...`
# starts a group: the patches after it, up to the next such line, belong to those tags. A patch
# before any such line belongs to every recipe. Tags: `android` (the Android recipe) and
# `switcher` (every 6.18 x86_64 recipe but Android). Patches apply only to the pinned 6.18 source.
#
# Options:
#   --jobs <n>               parallel make jobs (default: $JOBS, else the number of CPUs)
#   --build-dir <dir>        the object tree (default: <out>/<recipe>.build)
#   --firecracker <dir>      the Firecracker tree (default: upstream/firecracker of this checkout)
#   --patches <dir>          the kernel patches (default: upstream/patches/linux of this checkout)
#   --source-tag <tag>       another Amazon Linux tag the source is at (6.1 stays buildable; no
#                            patches apply to it)
#   --source-commit <sha>    the source's commit, 40 hex digits: a build refuses a source at
#                            another commit
#   --version <6.18|6.12|6.1>  the source's line: a build refuses a source of another line
#   --cross-compile <p>      the cross compiler prefix (default: x86_64-linux-gnu- for an x86_64
#                            recipe on another machine)
#   --config-only            stop after the configuration check; `config` holds the resolved
#                            configuration, no kernel is built and nothing is published
#   --attest-only            attest and publish the kernel the recipe's object tree already holds,
#                            from a run cut short after its build: nothing is patched, configured
#                            or built, and the resolved configuration is checked again
#   --recipe-digest          print the recipe's digest and exit; reads no source
#   --no-build               print the published kernel of this recipe after re-verifying it, or
#                            fail; reads no source and builds nothing
set -euo pipefail
export LC_ALL=C

AL_TAG=kernel6.18-6.18.48-109.150.amzn2023
AL_COMMIT=fb0c2f9564186d5d5facfbaf8ea01286b52d76d5
AL_VERSION=6.18

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=scripts/guest/pvm-source.sh
. "$here/pvm-source.sh"
repo=$(cd "$here/../.." && pwd)

die() {
    echo "build-kernel: $*" >&2
    exit 1
}

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

# The digest of standard input.
sha256_stream() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum | cut -d' ' -f1
    else
        shasum -a 256 | cut -d' ' -f1
    fi
}

# The permission bits of a file, in octal (GNU stat, then BSD stat).
mode_of() {
    stat -c %a "$1" 2>/dev/null || stat -f %Lp "$1"
}

# read_only <file>: a regular file, not a symlink, with no write bit.
read_only() {
    local mode
    [ -f "$1" ] && [ ! -L "$1" ] || return 1
    mode=$(mode_of "$1") || return 1
    (((8#$mode & 0222) == 0))
}

recipe=
source=
out=
jobs=
build=
firecracker=$repo/upstream/firecracker
patches=$repo/upstream/patches/linux
source_tag=
source_commit=
version_flag=
cross=
config_only=0
attest_only=0
recipe_digest=0
no_build=0
while [ $# -gt 0 ]; do
    case "$1" in
        --recipe) recipe=$2; shift 2 ;;
        --source) source=$2; shift 2 ;;
        --out) out=$2; shift 2 ;;
        --jobs) jobs=$2; shift 2 ;;
        --build-dir) build=$2; shift 2 ;;
        --firecracker) firecracker=$2; shift 2 ;;
        --patches) patches=$2; shift 2 ;;
        --source-tag) source_tag=$2; shift 2 ;;
        --source-commit) source_commit=$2; shift 2 ;;
        --version) version_flag=$2; shift 2 ;;
        --cross-compile) cross=$2; shift 2 ;;
        --config-only) config_only=1; shift ;;
        --attest-only) attest_only=1; shift ;;
        --recipe-digest) recipe_digest=1; shift ;;
        --no-build) no_build=1; shift ;;
        -h|--help) sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 0 ;;
        *) die "unknown argument $1" ;;
    esac
done
[ -n "$recipe" ] || die "--recipe is required"

# `building` is the hinge: without it nothing reads the source (no nproc, no compiler, no work
# tree), and the tag, commit and line come from the pins or the flags.
building=1
if [ "$recipe_digest" = 1 ] || [ "$no_build" = 1 ]; then
    building=0
    [ "$recipe_digest" = 0 ] || [ "$no_build" = 0 ] || die "--recipe-digest and --no-build exclude each other"
    [ -z "$source" ] || die "--recipe-digest and --no-build read no source; drop --source"
    [ "$config_only" = 0 ] && [ "$attest_only" = 0 ] \
        || die "--config-only and --attest-only build; they take no --recipe-digest or --no-build"
    [ "$no_build" = 0 ] || [ -n "$out" ] || die "--no-build needs the --out the kernel was published in"
else
    [ -n "$out" ] || die "--recipe, --source and --out are required"
    if [ -z "$source" ] && [ "$recipe" = pvm-x86_64 ]; then
        mkdir -p "$out"
        source=$out/$recipe.source
        fetch_pvm_source "$source"
    fi
    [ -n "$source" ] || die "--recipe, --source and --out are required"
fi
if [ -n "$source_commit" ] && ! [[ "$source_commit" =~ ^[0-9a-f]{40}$ ]]; then
    die "--source-commit takes 40 hex digits, not $source_commit"
fi
case "$version_flag" in
    '' | 6.18 | 6.12 | 6.1) ;;
    *) die "--version takes 6.18, 6.12 or 6.1, not $version_flag" ;;
esac

# The recipe: its architecture, its fragments and its patch tags.
backend_fragments=()
case "$recipe" in
    firecracker-aarch64) arch=aarch64 ;;
    cloud-hypervisor-aarch64) arch=aarch64; backend_fragments=(cloud-hypervisor) ;;
    firecracker-x86_64) arch=x86_64 ;;
    cloud-hypervisor-x86_64) arch=x86_64; backend_fragments=(cloud-hypervisor) ;;
    android-x86_64) arch=x86_64; backend_fragments=(android) ;;
    pvm-x86_64) arch=x86_64; backend_fragments=(pvm) ;;
    *) die "no recipe $recipe" ;;
esac
case "$arch" in
    x86_64) karch=x86_64; targets=(vmlinux bzImage) ;;
    aarch64) karch=arm64; targets=(Image) ;;
esac
if [ "$building" = 1 ]; then
    jobs=${jobs:-${JOBS:-$(nproc)}}
    if [ -z "$cross" ] && [ "$(uname -m)" != "$arch" ]; then
        case "$arch" in
            x86_64) cross=x86_64-linux-gnu- ;;
            aarch64) cross=aarch64-linux-gnu- ;;
        esac
    fi
    command -v "${cross}gcc" >/dev/null || die "no compiler ${cross}gcc"
fi

# The source's tag, commit and line: from the work tree, or without one from the pins and flags.
if [ "$building" = 1 ]; then
    source=$(cd "$source" && pwd)
    git -C "$source" rev-parse --git-dir >/dev/null 2>&1 || die "$source is not a git work tree"
    commit=$(git -C "$source" rev-parse HEAD)
    if [ "$recipe" = pvm-x86_64 ]; then
        [ -z "$source_tag" ] || die "the PVM recipe takes the PVM tree at its pinned commit, not a tag"
        [ "$commit" = "$PVM_COMMIT" ] || die "the PVM source is at $commit, not $PVM_COMMIT ($PVM_URL $PVM_BRANCH)"
        tag="$PVM_URL#$PVM_BRANCH"
        pinned=0
    elif [ -n "$source_tag" ] && [ "$source_tag" != "$AL_TAG" ]; then
        tagged=$(git -C "$source" rev-parse "refs/tags/$source_tag^{commit}" 2>/dev/null) \
            || die "the source has no tag $source_tag"
        [ "$commit" = "$tagged" ] || die "the source is at $commit, not at $source_tag ($tagged)"
        tag=$source_tag
        pinned=0
    else
        [ "$commit" = "$AL_COMMIT" ] || die "the source is at $commit, not at $AL_TAG ($AL_COMMIT)"
        tag=$AL_TAG
        pinned=1
    fi
    [ -z "$source_commit" ] || [ "$source_commit" = "$commit" ] \
        || die "the source is at $commit, not at --source-commit $source_commit"
    [ "$attest_only" = 1 ] || [ -z "$(git -C "$source" status --porcelain --ignored)" ] \
        || die "the source has local changes or untracked files; the build applies the recipe's patches itself"
    [ ! -e "$source/.config" ] || die "the source tree holds a configuration; run make mrproper there"
    version=$(make -s -C "$source" kernelversion | cut -d. -f1-2)
    [ -z "$version_flag" ] || [ "$version_flag" = "$version" ] \
        || die "the source is a $version kernel, not --version $version_flag"
elif [ "$recipe" = pvm-x86_64 ]; then
    [ -z "$source_tag" ] || die "the PVM recipe takes the PVM tree at its pinned commit, not a tag"
    tag="$PVM_URL#$PVM_BRANCH"
    commit=${source_commit:-$PVM_COMMIT}
    [ "$commit" = "$PVM_COMMIT" ] || die "the PVM recipe is pinned at $PVM_COMMIT, not $commit"
    version=${version_flag:-$PVM_VERSION}
    pinned=0
elif [ -n "$source_tag" ] && [ "$source_tag" != "$AL_TAG" ]; then
    [ -n "$source_commit" ] || die "another tag than the pin needs --source-commit"
    [ -n "$version_flag" ] || die "another tag than the pin needs --version"
    tag=$source_tag
    commit=$source_commit
    version=$version_flag
    pinned=0
else
    tag=$AL_TAG
    commit=${source_commit:-$AL_COMMIT}
    [ "$commit" = "$AL_COMMIT" ] || die "$AL_TAG is pinned at $AL_COMMIT, not $commit"
    version=${version_flag:-$AL_VERSION}
    [ "$version" = "$AL_VERSION" ] || die "$AL_TAG is a $AL_VERSION kernel, not $version"
    pinned=1
fi
case "$recipe:$version" in
    pvm-x86_64:6.12) ;;
    pvm-x86_64:*) die "the PVM recipe takes a 6.12 tree, not $version" ;;
    android-x86_64:6.18) ;;
    android-x86_64:*) die "the Android recipe is 6.18 only" ;;
    *:6.18|*:6.1) ;;
    *) die "no recipe for a $version kernel" ;;
esac

# The fragments, in order.
fragments=(common)
if [ "$version" = 6.18 ]; then
    fragments+=(crypto-6.18)
else
    fragments+=(crypto-legacy)
fi
[ "$arch" != x86_64 ] || fragments+=(x86_64)
fragments+=(${backend_fragments[@]+"${backend_fragments[@]}"})
tags=()
case "$recipe" in
    android-x86_64) tags=(android) ;;
    *-x86_64)
        if [ "$version" = 6.18 ] && [ "$recipe" != pvm-x86_64 ]; then
            fragments+=(switcher)
            tags=(switcher)
        fi
        ;;
esac
fragment_files=()
for name in ${fragments[@]+"${fragments[@]}"}; do
    file=$here/kernel/$name.config
    [ -f "$file" ] || die "no fragment $file"
    fragment_files+=("$file")
done

# The base configuration: upstream has no 6.12 configuration, so the PVM recipe starts from 6.18.
configs=$firecracker/resources/guest_configs
base=$configs/microvm-kernel-ci-$arch-$version.config
[ -f "$base" ] || base=$configs/microvm-kernel-ci-$arch-6.18.config
base_files=("$base" "$configs/ci.config" "$configs/nvme.config")
for file in ${base_files[@]+"${base_files[@]}"}; do
    [ -f "$file" ] || die "no base configuration $file"
done

# The patches: every untagged one and those of the recipe's tags, in series order.
patch_files=()
if [ "$pinned" = 1 ] && [ -f "$patches/series" ]; then
    group=()
    grouped=0
    while IFS= read -r line || [ -n "$line" ]; do
        line=${line#"${line%%[![:space:]]*}"}
        line=${line%"${line##*[![:space:]]}"}
        case "$line" in
            '') continue ;;
            '# recipe:'*)
                read -r -a group <<<"${line#'# recipe:'}"
                grouped=1
                continue
                ;;
            '#'*) continue ;;
        esac
        take=$((1 - grouped))
        for want in ${group[@]+"${group[@]}"}; do
            for have in ${tags[@]+"${tags[@]}"}; do
                [ "$want" != "$have" ] || take=1
            done
        done
        if [ "$take" = 1 ]; then
            [ -f "$patches/$line" ] || die "the series names $line, which is not in $patches"
            patch_files+=("$patches/$line")
        fi
    done <"$patches/series"
fi
for want in ${tags[@]+"${tags[@]}"}; do
    found=0
    if [ -f "$patches/series" ] && grep -Eq "^# recipe:.*[[:space:]]$want([[:space:]]|\$)" "$patches/series"; then
        found=1
    fi
    [ "$found" = 1 ] || die "the recipe $recipe needs the $want patches, and $patches/series lists none"
done

# The recipe's inputs: only what can change the kernel's bytes. A build writes these lines to
# <out>/<recipe>/inputs and digests the file; the two no-source modes digest the stream.
recipe_inputs() {
    local file
    echo "recipe=$recipe"
    echo "arch=$arch"
    echo "source=$tag"
    echo "source_commit=$commit"
    for file in ${base_files[@]+"${base_files[@]}"}; do echo "base $(basename "$file") $(sha256 "$file")"; done
    for file in ${fragment_files[@]+"${fragment_files[@]}"}; do echo "fragment $(basename "$file") $(sha256 "$file")"; done
    for file in ${patch_files[@]+"${patch_files[@]}"}; do echo "patch $(basename "$file") $(sha256 "$file")"; done
}

# check_config <config>: every line of every fragment holds (both `CONFIG_X=...` and
# `# CONFIG_X is not set`), and the options every guest depends on are built in. The failures
# are left in check_failures.
check_failures=()
check_config() {
    local config=$1 line option have
    check_failures=()
    [ -f "$config" ] || { check_failures=("no configuration $config"); return 1; }
    while IFS= read -r line; do
        case "$line" in
            '# CONFIG_'*' is not set')
                option=${line#'# '}
                option=${option%' is not set'}
                if grep -q "^$option=" "$config"; then
                    check_failures+=("$option is $(grep "^$option=" "$config" | cut -d= -f2-), not off")
                fi
                ;;
            CONFIG_*=*)
                if ! grep -qxF "$line" "$config"; then
                    option=${line%%=*}
                    have=$(grep "^$option=" "$config" | cut -d= -f2- || true)
                    check_failures+=("$option is ${have:-off}, not ${line#*=}")
                fi
                ;;
        esac
    done < <(cat ${fragment_files[@]+"${fragment_files[@]}"})
    # The last five give a guest's unused memory back to its host: without one of them a guest boots
    # and runs, and keeps every page it ever read.
    for option in CONFIG_VMGENID CONFIG_CGROUP_BPF CONFIG_PTP_1588_CLOCK CONFIG_NET_PTP_CLASSIFY \
        CONFIG_VSOCKETS CONFIG_VIRTIO_VSOCKETS CONFIG_DAMON CONFIG_DAMON_PADDR \
        CONFIG_DAMON_SYSFS CONFIG_DAMON_RECLAIM CONFIG_PAGE_REPORTING; do
        grep -qx "$option=y" "$config" || check_failures+=("$option is not built in")
    done
    # With either, a process of the guest reaches the agent's port without the host.
    for option in CONFIG_VSOCKETS_LOOPBACK CONFIG_VHOST_VSOCK; do
        ! grep -q "^$option=" "$config" || check_failures+=("$option is not off")
    done
    # A PVM guest relocates itself as it boots, by a table that the uncompressed kernel holds only
    # with this option, where its tree has it.
    option=CONFIG_RELOCATABLE_UNCOMPRESSED_KERNEL
    if [ "$recipe" = pvm-x86_64 ] && [ -n "$source" ] \
        && grep -qx "config ${option#CONFIG_}" "$source/arch/x86/Kconfig"; then
        grep -qx "$option=y" "$config" || check_failures+=("$option is not built in")
    fi
    [ "${#check_failures[@]}" -eq 0 ]
}

report_config() {
    printf 'build-kernel: the resolved configuration refuses the kernel: %s\n' \
        ${check_failures[@]+"${check_failures[@]}"} >&2
}

if [ "$recipe_digest" = 1 ]; then
    recipe_inputs | sha256_stream
    exit 0
fi

if [ "$no_build" = 1 ]; then
    recipe_sha256=$(recipe_inputs | sha256_stream)
    dest=$out/$recipe
    [ -d "$dest" ] || die "no kernel of $recipe is published in $out"
    dest=$(cd "$dest" && pwd)
    record=$dest/kernel-$arch-recipe-sha256-$recipe_sha256.env
    [ -e "$record" ] || die "no kernel of recipe digest $recipe_sha256 is published in $dest"
    read_only "$record" || die "$record is not a read-only regular file"
    AGENTRUN_KERNEL='' AGENTRUN_KERNEL_SHA256='' AGENTRUN_KERNEL_VERSION='' AGENTRUN_KERNEL_RELEASE=''
    AGENTRUN_KERNEL_SOURCE_TAG='' AGENTRUN_KERNEL_SOURCE_COMMIT='' AGENTRUN_KERNEL_RECIPE_SHA256=''
    AGENTRUN_KERNEL_SWITCHER_REVISION=''
    # shellcheck disable=SC1090
    . "$record"
    [ "$AGENTRUN_KERNEL_RECIPE_SHA256" = "$recipe_sha256" ] \
        || die "$record names recipe digest $AGENTRUN_KERNEL_RECIPE_SHA256, not $recipe_sha256"
    [ "$AGENTRUN_KERNEL_VERSION" = "$version" ] || die "$record names line $AGENTRUN_KERNEL_VERSION, not $version"
    [ "$AGENTRUN_KERNEL_SOURCE_TAG" = "$tag" ] || die "$record names tag $AGENTRUN_KERNEL_SOURCE_TAG, not $tag"
    [ "$AGENTRUN_KERNEL_SOURCE_COMMIT" = "$commit" ] \
        || die "$record names commit $AGENTRUN_KERNEL_SOURCE_COMMIT, not $commit"
    [ -n "$AGENTRUN_KERNEL" ] || die "$record names no kernel"
    kernel=$dest/$(basename "$AGENTRUN_KERNEL")
    for file in "$kernel" "$kernel.config" "$kernel.source-tag" "$kernel.source-commit" "$kernel.manifest"; do
        read_only "$file" || die "$file is not a read-only regular file"
    done
    [ "$(cat "$kernel.source-tag")" = "$tag" ] || die "$kernel.source-tag does not hold $tag"
    [ "$(cat "$kernel.source-commit")" = "$commit" ] || die "$kernel.source-commit does not hold $commit"
    if ! check_config "$kernel.config"; then
        report_config
        die "the published configuration of $kernel refuses it"
    fi
    [ "$(sha256 "$kernel")" = "$AGENTRUN_KERNEL_SHA256" ] \
        || die "$kernel does not hash to the record's $AGENTRUN_KERNEL_SHA256"
    echo "$kernel"
    exit 0
fi

# Publication needs cmp and flock: checked before the build, not after it.
if [ "$config_only" = 0 ]; then
    command -v cmp >/dev/null || die "cmp is required to publish the kernel"
    command -v flock >/dev/null || die "flock is required to publish the kernel"
fi

# The recipe's inputs and their digest. The patches are copied first: the build applies, records
# and reverts exactly those bytes, whatever happens to the series meanwhile.
dest=$out/$recipe
build=${build:-$out/$recipe.build}
mkdir -p "$dest" "$build"
dest=$(cd "$dest" && pwd)
build=$(cd "$build" && pwd)
rm -rf "$build/patches"
mkdir -p "$build/patches"
taken=()
for file in ${patch_files[@]+"${patch_files[@]}"}; do
    cp "$file" "$build/patches/"
    taken+=("$build/patches/$(basename "$file")")
done
patch_files=(${taken[@]+"${taken[@]}"})
recipe_inputs >"$dest/inputs"
recipe_sha256=$(sha256 "$dest/inputs")

# Apply the patches for the build; revert them whatever happens. The same trap removes a
# publication's staging directory, so a failed build leaves nothing half-published.
applied=()
staging=
revert() {
    local i
    for ((i = ${#applied[@]} - 1; i >= 0; i--)); do
        git -C "$source" apply -R -p1 "${applied[$i]}" || echo "build-kernel: could not revert ${applied[$i]}" >&2
    done
    if [ "${#applied[@]}" -gt 0 ] && [ -n "$(git -C "$source" status --porcelain --ignored)" ]; then
        echo "build-kernel: the source is not clean after the revert" >&2
    fi
    if [ -n "$staging" ] && [ -d "$staging" ]; then
        rm -rf "$staging"
    fi
}
trap revert EXIT
if [ "$attest_only" = 0 ]; then
    for file in ${patch_files[@]+"${patch_files[@]}"}; do
        git -C "$source" apply -p1 "$file" || die "$(basename "$file") does not apply"
        applied+=("$file")
    done
fi

# The switcher's interface revision, from the patched source.
switcher_revision=none
if [ "${#tags[@]}" -gt 0 ] && [ "${tags[0]}" = switcher ]; then
    if [ "$attest_only" = 1 ]; then
        revisions=$(grep -hoE '^\+#define[[:space:]]+[A-Z0-9_]*ASPACE[A-Z0-9_]*REVISION[[:space:]]+[0-9]+' \
            ${patch_files[@]+"${patch_files[@]}"} | awk '{print $3}' | sort -u)
    else
        revisions=$(grep -rhoE '^#define[[:space:]]+[A-Z0-9_]*ASPACE[A-Z0-9_]*REVISION[[:space:]]+[0-9]+' \
            "$source/include" "$source/arch/x86/include" 2>/dev/null | awk '{print $3}' | sort -u)
    fi
    [ "$(printf '%s\n' "$revisions" | grep -c .)" = 1 ] \
        || die "the switcher patch names no single interface revision (found: ${revisions:-none})"
    switcher_revision=$revisions
fi

# Configure: the base, then the fragment; olddefconfig resolves it.
kmake() {
    make -C "$source" O="$build" ARCH="$karch" CROSS_COMPILE="$cross" "$@"
}
if [ "$attest_only" = 1 ]; then
    [ -f "$build/.config" ] && [ -f "$build/vmlinux" ] && [ -f "$build/include/config/kernel.release" ] \
        || die "$build holds no built kernel to attest"
else
    awk 1 ${base_files[@]+"${base_files[@]}"} ${fragment_files[@]+"${fragment_files[@]}"} >"$build/.config"
    kmake -s olddefconfig
fi

# The configuration check, before the build: every line of the fragment holds, and the options
# every guest depends on are on.
if ! check_config "$build/.config"; then
    report_config
    exit 1
fi

if [ "$config_only" = 1 ]; then
    cp "$build/.config" "$dest/config"
    echo "build-kernel: $recipe: the resolved configuration holds the recipe (config only, no kernel built)"
    exit 0
fi

# Build.
if [ "$attest_only" = 1 ]; then
    release=$(cat "$build/include/config/kernel.release")
else
    kmake -j"$jobs" ${targets[@]+"${targets[@]}"}
    release=$(kmake -s kernelrelease)
fi
cp "$build/.config" "$dest/config"
config_sha256=$(sha256 "$dest/config")

virt=hardware
[ "$recipe" != pvm-x86_64 ] || virt=pvm
shipped=()
case "$arch" in
    aarch64)
        install -m 0444 "$build/arch/arm64/boot/Image" "$dest/Image.tmp"
        mv -f "$dest/Image.tmp" "$dest/Image"
        shipped=(Image)
        ;;
    x86_64)
        "${cross}objcopy" --strip-debug "$build/vmlinux" "$dest/vmlinux.tmp"
        chmod 0444 "$dest/vmlinux.tmp"
        mv -f "$dest/vmlinux.tmp" "$dest/vmlinux"
        install -m 0444 "$build/arch/x86/boot/bzImage" "$dest/bzImage.tmp"
        mv -f "$dest/bzImage.tmp" "$dest/bzImage"
        shipped=(vmlinux bzImage)
        ;;
esac

for kernel in ${shipped[@]+"${shipped[@]}"}; do
    {
        echo "schema_version=1"
        echo "kernel_sha256=$(sha256 "$dest/$kernel")"
        echo "kernel_release=$release"
        echo "recipe_sha256=$recipe_sha256"
        echo "config_sha256=$config_sha256"
        echo "switcher_revision=$switcher_revision"
        echo "virt=$virt"
    } >"$dest/$kernel.manifest.tmp"
    mv -f "$dest/$kernel.manifest.tmp" "$dest/$kernel.manifest"
done
{
    echo "recipe=$recipe"
    echo "source=$tag"
    echo "source_commit=$commit"
    echo "compiler=$("${cross}gcc" --version | head -n1)"
    echo "built_at=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
    for kernel in ${shipped[@]+"${shipped[@]}"}; do
        echo "$kernel $(stat -c %s "$dest/$kernel") $(sha256 "$dest/$kernel")"
    done
} >"$dest/build-record"

# Publication, under one lock per recipe digest: every file staged 0444 in a directory of its
# own, then linked one by one under its content-addressed name, the record last.
publish() { # <staged file>: never replaces other bytes
    local target
    target=$dest/$(basename "$1")
    if [ -e "$target" ] || [ -L "$target" ]; then
        [ -f "$target" ] && [ ! -L "$target" ] && cmp -s "$1" "$target" \
            || die "$target exists with other bytes; a publication never replaces them"
        return 0
    fi
    ln "$1" "$target" 2>/dev/null || { [ -f "$target" ] && [ ! -L "$target" ] && cmp -s "$1" "$target"; } \
        || die "cannot publish $target"
}
exec 8>"$dest/.kernel-recipe-sha256-$recipe_sha256.lock"
flock 8
release_name=$(printf '%s\n' "$release" | sed -E 's/(.*[[:digit:]]).*/\1/')
staging=$(mktemp -d "$dest/.kernel-publish.XXXXXX")
staged=()
first=
first_sha256=
for kernel in ${shipped[@]+"${shipped[@]}"}; do
    digest=$(sha256 "$dest/$kernel")
    name=$kernel-$release_name-$arch-recipe-sha256-$recipe_sha256-binary-sha256-$digest
    cp "$dest/$kernel" "$staging/$name"
    staged+=("$name")
    if [ -z "$first" ]; then
        first=$name
        first_sha256=$digest
        cp "$dest/config" "$staging/$name.config"
        printf '%s\n' "$tag" >"$staging/$name.source-tag"
        printf '%s\n' "$commit" >"$staging/$name.source-commit"
        staged+=("$name.config" "$name.source-tag" "$name.source-commit")
    fi
    cp "$dest/$kernel.manifest" "$staging/$name.manifest"
    staged+=("$name.manifest")
done
# The configuration check again, on the configuration being published.
if ! check_config "$staging/$first.config"; then
    report_config
    die "the configuration to publish refuses the kernel"
fi
sums=SHA256SUMS-$recipe_sha256-$first_sha256
for name in ${staged[@]+"${staged[@]}"}; do
    printf '%s  %s\n' "$(sha256 "$staging/$name")" "$name"
done >"$staging/$sums"
staged+=("$sums")
record=kernel-$arch-recipe-sha256-$recipe_sha256.env
{
    printf 'AGENTRUN_KERNEL=%q\n' "$dest/$first"
    printf 'AGENTRUN_KERNEL_SHA256=%q\n' "$first_sha256"
    printf 'AGENTRUN_KERNEL_VERSION=%q\n' "$version"
    printf 'AGENTRUN_KERNEL_RELEASE=%q\n' "$release"
    printf 'AGENTRUN_KERNEL_SOURCE_TAG=%q\n' "$tag"
    printf 'AGENTRUN_KERNEL_SOURCE_COMMIT=%q\n' "$commit"
    printf 'AGENTRUN_KERNEL_RECIPE_SHA256=%q\n' "$recipe_sha256"
    printf 'AGENTRUN_KERNEL_SWITCHER_REVISION=%q\n' "$switcher_revision"
} >"$staging/$record"
chmod 0444 "$staging"/*
for name in ${staged[@]+"${staged[@]}"}; do
    publish "$staging/$name"
done
publish "$staging/$record"
rm -rf "$staging"
staging=

echo "build-kernel: $recipe $release in $dest"
echo "build-kernel: published $dest/$first"
cat "$dest/${shipped[0]}.manifest"
