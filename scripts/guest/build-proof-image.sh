#!/usr/bin/env bash
# Builds the root images of the VMM binary tests' proof guest: an ext4 root for Firecracker and a
# squashfs root for Cloud Hypervisor, each holding only a static /init built from
# scripts/guest/proof-init.c (which states the console protocol the tests read) and the mount
# points /dev, /proc and /sys.
#
#   scripts/guest/build-proof-image.sh [--arch <aarch64|x86_64>] [--cc <compiler>]
#                                      [--ext4 <image>] [--squashfs <image>] [--check]
#
# At least one image is named. --arch defaults to this machine's. --check builds nothing: it
# exits 0 where the tools of the named images are here, else 1, naming each one missing (the
# binary tests build the image they need where AGENTRUN_*_ROOTFS is unset, and skip where this
# fails).
#
# The init's compiler: --cc where given; else musl's for the architecture, the first of
# `<arch>-linux-musl-gcc` on PATH, `musl-gcc` for this machine's own, the one scripts/verify.py
# caches ($XDG_CACHE_HOME/agentrun/musl/<version>-<arch>), and, for another architecture, musl
# built once into $XDG_CACHE_HOME/agentrun/guest with the GNU cross compiler `<arch>-linux-gnu-gcc`.
# The init needs no kernel headers. Both images are in 4096-byte blocks (the tests' drives have
# 4096-byte logical blocks), their times 0; the guests mount them read-only.
set -euo pipefail
export LC_ALL=C

UUID=00000000-0000-4000-8000-0000000000f1
EXT4_SIZE=8M

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=common.sh
. "$here/common.sh"

arch=$(uname -m)
cc=
ext4=
squashfs=
check=0
while [ $# -gt 0 ]; do
    case "$1" in
        --arch) arch=$2; shift 2 ;;
        --cc) cc=$2; shift 2 ;;
        --ext4) ext4=$2; shift 2 ;;
        --squashfs) squashfs=$2; shift 2 ;;
        --check) check=1; shift ;;
        *) die "unknown argument $1" ;;
    esac
done
case "$arch" in
    aarch64 | x86_64) ;;
    *) die "no architecture $arch" ;;
esac
[ -n "$ext4" ] || [ -n "$squashfs" ] || die "name an image: --ext4 <image>, --squashfs <image>"
[ "$(uname -s)" = Linux ] || die "the images are built on Linux"

cache=${XDG_CACHE_HOME:-$HOME/.cache}/agentrun

# The init's compiler, found without building anything; empty where musl must be built first.
found_cc() {
    local candidate
    for candidate in "$arch-linux-musl-gcc" "$([ "$arch" = "$(uname -m)" ] && echo musl-gcc)"; do
        if [ -n "$candidate" ] && command -v "$candidate" >/dev/null; then
            command -v "$candidate"
            return
        fi
    done
    for candidate in "$cache/musl/$MUSL_VERSION-$arch/bin/musl-gcc" \
        "$cache/guest/musl-$arch/bin/musl-gcc"; do
        if [ -x "$candidate" ]; then
            echo "$candidate"
            return
        fi
    done
    true
}

missing=
if [ -n "$cc" ]; then
    command -v "$cc" >/dev/null || missing="$missing the compiler $cc;"
else
    cc=$(found_cc)
fi
if [ -z "$cc" ]; then
    if [ "$arch" = "$(uname -m)" ] || ! command -v "$arch-linux-gnu-gcc" >/dev/null; then
        missing="$missing a musl C compiler for $arch (musl-gcc, $arch-linux-musl-gcc,"
        missing="$missing or $arch-linux-gnu-gcc to build one; or give --cc);"
    fi
fi
command -v readelf >/dev/null || missing="$missing readelf (binutils);"
if [ -n "$ext4" ]; then
    command -v mke2fs >/dev/null || missing="$missing mke2fs (e2fsprogs);"
fi
if [ -n "$squashfs" ]; then
    command -v mksquashfs >/dev/null || missing="$missing mksquashfs (squashfs-tools);"
fi
if [ -n "$missing" ]; then
    echo "${0##*/}: missing:$missing" >&2
    exit 1
fi
[ "$check" -eq 0 ] || exit 0

[ -n "$cc" ] || cc=$(musl_cc "$arch" "$cache/guest")
work=$(mktemp -d "${TMPDIR:-/tmp}/agentrun-proof-image.XXXXXX")
trap 'rm -rf "$work"' EXIT
tree=$work/tree
mkdir -p "$tree/dev" "$tree/proc" "$tree/sys"
"$cc" -static -s -O2 -Wall -Wextra -Werror -o "$tree/init" "$here/proof-init.c" \
    || die "cannot build the init with $cc"
is_static "$tree/init" || die "the init is not a static ELF"
want_machine=$([ "$arch" = x86_64 ] && echo "X86-64" || echo "AArch64")
readelf -h "$tree/init" | grep -q "Machine:.*$want_machine" || die "the init is not an $arch ELF"
chmod 0755 "$tree/init"
find "$tree" -exec touch -h -d @0 {} +

export SOURCE_DATE_EPOCH=0
if [ -n "$ext4" ]; then
    rm -f "$ext4.tmp"
    mke2fs -q -F -t ext4 -b 4096 -O ^has_journal -L agentrun-proof \
        -U "$UUID" -E "root_owner=0:0,hash_seed=$UUID" -d "$tree" "$ext4.tmp" "$EXT4_SIZE" \
        || die "mke2fs failed"
    chmod 0644 "$ext4.tmp"
    mv -f "$ext4.tmp" "$ext4"
    echo "proof image $ext4 (ext4, $arch): $(stat -c %s "$ext4") bytes"
fi
if [ -n "$squashfs" ]; then
    rm -f "$squashfs.tmp"
    mksquashfs "$tree" "$squashfs.tmp" -noappend -all-root -no-xattrs -no-progress >/dev/null \
        || die "mksquashfs failed"
    chmod 0644 "$squashfs.tmp"
    mv -f "$squashfs.tmp" "$squashfs"
    echo "proof image $squashfs (squashfs, $arch): $(stat -c %s "$squashfs") bytes"
fi
