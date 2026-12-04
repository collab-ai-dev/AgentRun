#!/usr/bin/env bash
# Builds a small base root filesystem for the acceptance runs, which take any plain filesystem
# image as a template's root until template roots are built from OCI images: the Alpine
# minirootfs pinned by SHA-256, as three images of one tree.
#
#   scripts/guest/build-base-rootfs.sh --arch <aarch64|x86_64> --out-dir <dir> [--disk-mib <n>]
#
# Output in <out-dir>:
#   base-rootfs.ext4    the tree as a plain ext4 filesystem (--base-rootfs)
#   base-rootfs.erofs   the tree as one EROFS layer as a template layer is made (4096-byte blocks,
#                       no inline data, label ar-noinline, padded to whole 2 MiB): the lower
#                       image an overlay root mounts (agentrun_lower)
#   disk.ext4           an empty sparse writable disk with upper/ and work/ (agentrun_root), of
#                       --disk-mib MiB (default 1024)
#   SHA256SUMS
# Every entry is root's (the tarball's owners); the filesystems' UUIDs are fixed.
set -euo pipefail
export LC_ALL=C

ALPINE_VERSION=3.24.4
ALPINE_SHA256_aarch64=4b14c18f7e90a063b61462ea1462a5732c154bf6adad594974fe6487cd98a8de
ALPINE_SHA256_x86_64=cdaa38cb8de3537967ee5b6c9b6cd00cc962da2b018e6eea48696bb274923012
ROOT_UUID=00000000-0000-4000-8000-0000000000b1
DISK_UUID=00000000-0000-4000-8000-0000000000d1
HASH_SEED=00000000-0000-4000-8000-0000000000e1

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=common.sh
. "$here/common.sh"

arch=
out=
disk_mib=1024
mkfs=mkfs.erofs
while [ $# -gt 0 ]; do
    case "$1" in
        --arch) arch=$2; shift 2 ;;
        --out-dir) out=$2; shift 2 ;;
        --disk-mib) disk_mib=$2; shift 2 ;;
        --mkfs-erofs) mkfs=$2; shift 2 ;;
        *) die "unknown argument $1" ;;
    esac
done
[ -n "$arch" ] && [ -n "$out" ] || die "--arch and --out-dir are required"
case "$arch" in
    aarch64) want=$ALPINE_SHA256_aarch64 ;;
    x86_64) want=$ALPINE_SHA256_x86_64 ;;
    *) die "no architecture $arch" ;;
esac
mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$out/.work
mkdir -p "$work"

tarball=$work/alpine-minirootfs-$ALPINE_VERSION-$arch.tar.gz
minor=${ALPINE_VERSION%.*}
fetch_pinned "https://dl-cdn.alpinelinux.org/alpine/v$minor/releases/$arch/alpine-minirootfs-$ALPINE_VERSION-$arch.tar.gz" \
    "$want" "$tarball"

# The tree, as a tarball with an empty resolver file added (the network init writes it).
gzip -dc "$tarball" >"$work/root.tar"
extra=$work/extra
rm -rf "$extra"
mkdir -p "$extra/etc"
: >"$extra/etc/resolv.conf"
chmod 0644 "$extra/etc/resolv.conf"
tar --numeric-owner --owner=0 --group=0 --mtime=@0 -rf "$work/root.tar" -C "$extra" ./etc/resolv.conf

# The plain ext4 image, sized to its tree with room to spare.
tree_kib=$(($(stat -c %s "$work/root.tar") / 1024))
ext4_mib=$(((tree_kib * 2 / 1024) + 64))
rm -f "$out/base-rootfs.ext4"
E2FSPROGS_FAKE_TIME=1 mkfs.ext4 -q -F -b 4096 -L base-rootfs -U "$ROOT_UUID" \
    -E "root_owner=0:0,hash_seed=$HASH_SEED" -d "$work/root.tar" "$out/base-rootfs.ext4" "${ext4_mib}M" \
    || die "mkfs.ext4 cannot take the tarball (it needs e2fsprogs 1.47.1 or later with libarchive)"
e2fsck -fn "$out/base-rootfs.ext4" >/dev/null || die "e2fsck refuses base-rootfs.ext4"

# The EROFS layer.
rm -f "$out/base-rootfs.erofs"
"$mkfs" -b 4096 -T0 --mkfs-time -E noinline_data -U "$ROOT_UUID" -L ar-noinline --tar=f "$out/base-rootfs.erofs" "$work/root.tar" \
    >"$work/mkfs.log" || die "mkfs.erofs failed (see $work/mkfs.log)"
size=$(stat -c %s "$out/base-rootfs.erofs")
truncate -s $(((size + 2097151) / 2097152 * 2097152)) "$out/base-rootfs.erofs"
fsck.erofs "$out/base-rootfs.erofs" >/dev/null || die "fsck.erofs refuses base-rootfs.erofs"

# The writable disk: upper/ and work/, root's, mode 0755.
disk=$work/disk
rm -rf "$disk"
mkdir -p "$disk/upper" "$disk/work"
chmod 0755 "$disk/upper" "$disk/work"
tar --numeric-owner --owner=0 --group=0 --mtime=@0 -cf "$work/disk.tar" -C "$disk" ./upper ./work
rm -f "$out/disk.ext4"
E2FSPROGS_FAKE_TIME=1 mkfs.ext4 -q -F -b 4096 -L agentrun-disk -U "$DISK_UUID" \
    -E "root_owner=0:0,hash_seed=$HASH_SEED,lazy_itable_init=1,nodiscard" -d "$work/disk.tar" \
    "$out/disk.ext4" "${disk_mib}M"
e2fsck -fn "$out/disk.ext4" >/dev/null || die "e2fsck refuses disk.ext4"

chmod 0444 "$out/base-rootfs.ext4" "$out/base-rootfs.erofs"
(cd "$out" && sha256sum base-rootfs.ext4 base-rootfs.erofs disk.ext4 >SHA256SUMS)
{
    echo "alpine_minirootfs=$ALPINE_VERSION"
    echo "alpine_minirootfs_sha256=$want"
    echo "arch=$arch"
} >"$out/SOURCE"
rm -rf "$work"
cat "$out/SHA256SUMS"
