#!/usr/bin/env bash
# Builds the guest kernel of one recipe and its attestation.
#
#   scripts/guest/build-kernel.sh --recipe <recipe> --source <linux tree> --out <dir> [options]
#
# Inputs, in order: the source (a git work tree at the recipe's pinned tag and commit, with no
# local changes), the recipe's patches from upstream/patches/linux (applied for the build and
# reverted after it), Firecracker's CI base configuration from the pinned Firecracker tree
# (microvm-kernel-ci-<arch>-<version>.config, then ci.config, then nvme.config), the recipe's
# fragment from scripts/guest/kernel, `make olddefconfig`, the configuration check, and the
# targets of the architecture (`vmlinux bzImage` on x86_64, `Image` on aarch64).
#
# Output in <out>/<recipe>/: each kernel with its attestation `<kernel>.manifest` (schema_version,
# kernel_sha256, kernel_release, recipe_sha256, config_sha256, switcher_revision), `config` (the
# resolved configuration), `inputs` (the recipe's inputs, whose digest is recipe_sha256) and
# `build-record` (compiler, source and time; informational).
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
#   --jobs <n>            parallel make jobs (default: $JOBS, else the number of CPUs)
#   --build-dir <dir>     the object tree (default: <out>/<recipe>.build)
#   --firecracker <dir>   the Firecracker tree (default: upstream/firecracker of this checkout)
#   --patches <dir>       the kernel patches (default: upstream/patches/linux of this checkout)
#   --source-tag <tag>    another Amazon Linux tag the source is at (6.1 stays buildable; no
#                         patches apply to it)
#   --cross-compile <p>   the cross compiler prefix (default: x86_64-linux-gnu- for an x86_64
#                         recipe on another machine)
#   --config-only         stop after the configuration check; `config` holds the resolved
#                         configuration and no kernel is built
#   --attest-only         attest the kernel the recipe's object tree already holds, from a run
#                         cut short after its build: nothing is patched, configured or built, and
#                         the resolved configuration is checked again
set -euo pipefail
export LC_ALL=C

AL_TAG=kernel6.18-6.18.48-109.150.amzn2023
AL_COMMIT=fb0c2f9564186d5d5facfbaf8ea01286b52d76d5
PVM_URL=https://github.com/virt-pvm/linux
PVM_BRANCH=pvm-612
# The branch moves; its head on the day of the pin (6.12.33), fetched by itself.
PVM_COMMIT=9a5f15e83e894eeb4f8e56dbb146d325d405e754

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)

die() {
    echo "build-kernel: $*" >&2
    exit 1
}

sha256() {
    sha256sum "$1" | cut -d' ' -f1
}

recipe=
source=
out=
jobs=${JOBS:-$(nproc)}
build=
firecracker=$repo/upstream/firecracker
patches=$repo/upstream/patches/linux
source_tag=
cross=
config_only=0
attest_only=0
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
        --cross-compile) cross=$2; shift 2 ;;
        --config-only) config_only=1; shift ;;
        --attest-only) attest_only=1; shift ;;
        -h|--help) sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 0 ;;
        *) die "unknown argument $1" ;;
    esac
done
[ -n "$recipe" ] && [ -n "$source" ] && [ -n "$out" ] || die "--recipe, --source and --out are required"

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
if [ -z "$cross" ] && [ "$(uname -m)" != "$arch" ]; then
    case "$arch" in
        x86_64) cross=x86_64-linux-gnu- ;;
        aarch64) cross=aarch64-linux-gnu- ;;
    esac
fi
command -v "${cross}gcc" >/dev/null || die "no compiler ${cross}gcc"

# The source, at its pin.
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
[ "$attest_only" = 1 ] || [ -z "$(git -C "$source" status --porcelain --ignored)" ] \
    || die "the source has local changes or untracked files; the build applies the recipe's patches itself"
[ ! -e "$source/.config" ] || die "the source tree holds a configuration; run make mrproper there"
version=$(make -s -C "$source" kernelversion | cut -d. -f1-2)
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
fragments+=("${backend_fragments[@]}")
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
for name in "${fragments[@]}"; do
    file=$here/kernel/$name.config
    [ -f "$file" ] || die "no fragment $file"
    fragment_files+=("$file")
done

# The base configuration: upstream has no 6.12 configuration, so the PVM recipe starts from 6.18.
configs=$firecracker/resources/guest_configs
base=$configs/microvm-kernel-ci-$arch-$version.config
[ -f "$base" ] || base=$configs/microvm-kernel-ci-$arch-6.18.config
base_files=("$base" "$configs/ci.config" "$configs/nvme.config")
for file in "${base_files[@]}"; do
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
        for want in "${group[@]}"; do
            for have in "${tags[@]}"; do
                [ "$want" != "$have" ] || take=1
            done
        done
        if [ "$take" = 1 ]; then
            [ -f "$patches/$line" ] || die "the series names $line, which is not in $patches"
            patch_files+=("$patches/$line")
        fi
    done <"$patches/series"
fi
for want in "${tags[@]}"; do
    found=0
    if [ -f "$patches/series" ] && grep -Eq "^# recipe:.*[[:space:]]$want([[:space:]]|\$)" "$patches/series"; then
        found=1
    fi
    [ "$found" = 1 ] || die "the recipe $recipe needs the $want patches, and $patches/series lists none"
done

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
for file in "${patch_files[@]}"; do
    cp "$file" "$build/patches/"
    taken+=("$build/patches/$(basename "$file")")
done
patch_files=("${taken[@]}")
{
    echo "recipe=$recipe"
    echo "arch=$arch"
    echo "source=$tag"
    echo "source_commit=$commit"
    for file in "${base_files[@]}"; do echo "base $(basename "$file") $(sha256 "$file")"; done
    for file in "${fragment_files[@]}"; do echo "fragment $(basename "$file") $(sha256 "$file")"; done
    for file in "${patch_files[@]}"; do echo "patch $(basename "$file") $(sha256 "$file")"; done
} >"$dest/inputs"
recipe_sha256=$(sha256 "$dest/inputs")

# Apply the patches for the build; revert them whatever happens.
applied=()
revert() {
    local i
    for ((i = ${#applied[@]} - 1; i >= 0; i--)); do
        git -C "$source" apply -R -p1 "${applied[$i]}" || echo "build-kernel: could not revert ${applied[$i]}" >&2
    done
    if [ "${#applied[@]}" -gt 0 ] && [ -n "$(git -C "$source" status --porcelain --ignored)" ]; then
        echo "build-kernel: the source is not clean after the revert" >&2
    fi
}
trap revert EXIT
if [ "$attest_only" = 0 ]; then
    for file in "${patch_files[@]}"; do
        git -C "$source" apply -p1 "$file" || die "$(basename "$file") does not apply"
        applied+=("$file")
    done
fi

# The switcher's interface revision, from the patched source.
switcher_revision=none
if [ "${#tags[@]}" -gt 0 ] && [ "${tags[0]}" = switcher ]; then
    if [ "$attest_only" = 1 ]; then
        revisions=$(grep -hoE '^\+#define[[:space:]]+[A-Z0-9_]*ASPACE[A-Z0-9_]*REVISION[[:space:]]+[0-9]+' \
            "${patch_files[@]}" | awk '{print $3}' | sort -u)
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
    awk 1 "${base_files[@]}" "${fragment_files[@]}" >"$build/.config"
    kmake -s olddefconfig
fi

# The configuration check: every line of the fragment holds, and the options every guest depends
# on are on.
check_failures=()
while IFS= read -r line; do
    case "$line" in
        '# CONFIG_'*' is not set')
            option=${line#'# '}
            option=${option%' is not set'}
            if grep -q "^$option=" "$build/.config"; then
                check_failures+=("$option is $(grep "^$option=" "$build/.config" | cut -d= -f2-), not off")
            fi
            ;;
        CONFIG_*=*)
            if ! grep -qxF "$line" "$build/.config"; then
                option=${line%%=*}
                have=$(grep "^$option=" "$build/.config" | cut -d= -f2- || true)
                check_failures+=("$option is ${have:-off}, not ${line#*=}")
            fi
            ;;
    esac
done < <(cat "${fragment_files[@]}")
for option in CONFIG_VMGENID CONFIG_CGROUP_BPF CONFIG_PTP_1588_CLOCK CONFIG_NET_PTP_CLASSIFY; do
    grep -qx "$option=y" "$build/.config" || check_failures+=("$option is not built in")
done
if [ "${#check_failures[@]}" -gt 0 ]; then
    printf 'build-kernel: the resolved configuration refuses the kernel: %s\n' "${check_failures[@]}" >&2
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
    kmake -j"$jobs" "${targets[@]}"
    release=$(kmake -s kernelrelease)
fi
cp "$build/.config" "$dest/config"
config_sha256=$(sha256 "$dest/config")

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

for kernel in "${shipped[@]}"; do
    {
        echo "schema_version=1"
        echo "kernel_sha256=$(sha256 "$dest/$kernel")"
        echo "kernel_release=$release"
        echo "recipe_sha256=$recipe_sha256"
        echo "config_sha256=$config_sha256"
        echo "switcher_revision=$switcher_revision"
    } >"$dest/$kernel.manifest.tmp"
    mv -f "$dest/$kernel.manifest.tmp" "$dest/$kernel.manifest"
done
{
    echo "recipe=$recipe"
    echo "source=$tag"
    echo "source_commit=$commit"
    echo "compiler=$("${cross}gcc" --version | head -n1)"
    echo "built_at=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
    for kernel in "${shipped[@]}"; do
        echo "$kernel $(stat -c %s "$dest/$kernel") $(sha256 "$dest/$kernel")"
    done
} >"$dest/build-record"
echo "build-kernel: $recipe $release in $dest"
cat "$dest/${shipped[0]}.manifest"
