#!/usr/bin/env bash
# Builds erofs-utils at its pinned release (mkfs.erofs and fsck.erofs 1.9.4) into a prefix, for a
# machine whose distribution carries an older one. The tag is fetched by itself and refused unless
# it is the pinned commit. Uncompressed images need no compression library, so none is linked.
#
#   scripts/guest/build-erofs-utils.sh --work <dir> --prefix <dir>
#
# Needs git, autoconf, automake, libtool, pkg-config and uuid-dev.
# JOBS bounds the parallel jobs of make (default: the number of CPUs).
set -euo pipefail
export LC_ALL=C

EROFS_UTILS_URL=https://github.com/erofs/erofs-utils
EROFS_UTILS_TAG=v1.9.4
EROFS_UTILS_COMMIT=f36cadb5c563995ab3aa8572a60ed6b721b9557d

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=common.sh
. "$here/common.sh"

work=
prefix=
while [ $# -gt 0 ]; do
    case "$1" in
        --work) work=$2; shift 2 ;;
        --prefix) prefix=$2; shift 2 ;;
        *) die "unknown argument $1" ;;
    esac
done
[ -n "$work" ] && [ -n "$prefix" ] || die "--work and --prefix are required"
mkdir -p "$work" "$prefix"
src=$(cd "$work" && pwd)/erofs-utils
prefix=$(cd "$prefix" && pwd)

rm -rf "$src"
git -c advice.detachedHead=false clone -q --depth 1 --branch "$EROFS_UTILS_TAG" "$EROFS_UTILS_URL" "$src"
commit=$(git -C "$src" rev-parse HEAD)
[ "$commit" = "$EROFS_UTILS_COMMIT" ] || die "$EROFS_UTILS_TAG is $commit, not the pinned $EROFS_UTILS_COMMIT"
(
    cd "$src"
    ./autogen.sh >/dev/null
    ./configure -q --prefix="$prefix" --disable-lz4 --disable-lzma --without-zlib --without-libdeflate \
        --without-libzstd --without-qpl --without-xxhash --disable-fuse --without-selinux
    make -s -j"${JOBS:-$(nproc)}"
    make -s install
) || die "cannot build erofs-utils $EROFS_UTILS_TAG"
rm -rf "$src"
"$prefix/bin/mkfs.erofs" --version | head -n1
