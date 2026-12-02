#!/usr/bin/env bash
# Builds the tools drive's static busybox from its release pinned by SHA-256, with
# scripts/guest/busybox.config turned on over `allnoconfig`, for one architecture.
#
#   scripts/guest/build-busybox.sh --arch <aarch64|x86_64> --work <dir> --out <file>
#
# The binary is static musl; the build refuses one that lacks an applet the init runs.
# JOBS bounds the parallel jobs of make (default: the number of CPUs).
set -euo pipefail
export LC_ALL=C

BUSYBOX_VERSION=1.37.0
BUSYBOX_SHA256=3311dff32e746499f4df0d5df04d7eb396382d7e108bb9250e7b519b837043a4
# The applets the drive links, then the one more the init runs through `busybox`.
APPLETS="sh mount umount mkdir rmdir pivot_root cat rm ln chmod"

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=common.sh
. "$here/common.sh"

arch=
work=
out=
while [ $# -gt 0 ]; do
    case "$1" in
        --arch) arch=$2; shift 2 ;;
        --work) work=$2; shift 2 ;;
        --out) out=$2; shift 2 ;;
        *) die "unknown argument $1" ;;
    esac
done
[ -n "$arch" ] && [ -n "$work" ] && [ -n "$out" ] || die "--arch, --work and --out are required"
case "$arch" in
    aarch64 | x86_64) ;;
    *) die "no architecture $arch" ;;
esac
mkdir -p "$work"
work=$(cd "$work" && pwd)

cc=$(musl_cc "$arch" "$work")
headers=$(linux_headers "$arch" "$work")
tarball=$work/busybox-$BUSYBOX_VERSION.tar.bz2
fetch_pinned "https://busybox.net/downloads/busybox-$BUSYBOX_VERSION.tar.bz2" "$BUSYBOX_SHA256" "$tarball"

src=$work/busybox-$BUSYBOX_VERSION-$arch
rm -rf "$src"
mkdir -p "$src"
tar -xjf "$tarball" -C "$src" --strip-components=1
# Another architecture's binary is stripped and archived by its GNU cross binutils.
cross=
[ "$arch" = "$(uname -m)" ] || cross=$arch-linux-gnu-
bmake() {
    make -C "$src" CROSS_COMPILE="$cross" CC="$cc" HOSTCC=gcc ARCH="$arch" \
        EXTRA_CFLAGS="-isystem $headers" EXTRA_LDFLAGS=-static "$@"
}
# allnoconfig, the fragment's options turned on, then oldconfig takes the defaults of what they
# make visible.
bmake -s allnoconfig >/dev/null
while IFS= read -r line; do
    case "$line" in
        CONFIG_*=y)
            option=${line%%=*}
            sed -i "/^# $option is not set\$/d; /^$option=/d" "$src/.config"
            echo "$line" >>"$src/.config"
            ;;
    esac
done <"$here/busybox.config"
{ yes "" || true; } | bmake -s oldconfig >/dev/null
while IFS= read -r line; do
    case "$line" in
        CONFIG_*=y)
            grep -qxF "$line" "$src/.config" || die "the configuration does not hold $line"
            ;;
    esac
done <"$here/busybox.config"
SOURCE_DATE_EPOCH=0 KCONFIG_NOTIMESTAMP=1 bmake -s -j"${JOBS:-$(nproc)}" busybox

binary=$src/busybox
is_static "$binary" || die "busybox is not a static ELF"
# The applet check: the build's own link list, and the binary's when it runs on this machine.
bmake -s busybox.links >/dev/null
listed=
[ "$arch" != "$(uname -m)" ] || listed=$("$binary" --list)
missing=
for applet in $APPLETS; do
    grep -qE "/$applet\$" "$src/busybox.links" || missing="$missing $applet"
    if [ -n "$listed" ] && ! printf '%s\n' "$listed" | grep -qxF "$applet"; then
        missing="$missing $applet(binary)"
    fi
done
[ -z "$missing" ] || die "busybox lacks the applets$missing"

mkdir -p "$(dirname "$out")"
install -m 0755 "$binary" "$out.tmp"
mv -f "$out.tmp" "$out"
echo "busybox $BUSYBOX_VERSION $arch: $(stat -c %s "$out") bytes, sha256 $(sha256 "$out")"
rm -rf "$src"
