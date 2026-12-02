#!/usr/bin/env bash
# Builds the tools drive's static bubblewrap from its release pinned by SHA-256, linked with the
# shim in scripts/guest/bwrap-shim in place of libcap: the shim refuses every capability named in
# --cap-add or --cap-drop (the agent passes only --cap-drop ALL). No SELinux.
#
#   scripts/guest/build-bubblewrap.sh --arch <aarch64|x86_64> --work <dir> --out <file>
set -euo pipefail
export LC_ALL=C

BWRAP_VERSION=0.11.0
BWRAP_SHA256=988fd6b232dafa04b8b8198723efeaccdb3c6aa9c1c7936219d5791a8b7a8646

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
tarball=$work/bubblewrap-$BWRAP_VERSION.tar.xz
fetch_pinned "https://github.com/containers/bubblewrap/releases/download/v$BWRAP_VERSION/bubblewrap-$BWRAP_VERSION.tar.xz" \
    "$BWRAP_SHA256" "$tarball"

src=$work/bubblewrap-$BWRAP_VERSION-$arch
rm -rf "$src"
mkdir -p "$src"
tar -xJf "$tarball" -C "$src" --strip-components=1
printf '#define PACKAGE_STRING "bubblewrap %s"\n' "$BWRAP_VERSION" >"$src/config.h"

"$cc" -static -O2 -D_GNU_SOURCE -I"$src" -I"$here/bwrap-shim" -isystem "$headers" \
    -Wall -Werror=implicit-function-declaration -Werror=incompatible-pointer-types \
    -ffile-prefix-map="$src"=bubblewrap -ffile-prefix-map="$here"=shim \
    -o "$src/bwrap" \
    "$src/bubblewrap.c" "$src/bind-mount.c" "$src/network.c" "$src/utils.c" \
    "$here/bwrap-shim/capshim.c"
case "$arch" in
    "$(uname -m)") strip "$src/bwrap" ;;
    *) "$arch-linux-gnu-strip" "$src/bwrap" ;;
esac
is_static "$src/bwrap" || die "bwrap is not a static ELF"
if [ "$arch" = "$(uname -m)" ]; then
    "$src/bwrap" --version | grep -qxF "bubblewrap $BWRAP_VERSION" || die "bwrap does not report $BWRAP_VERSION"
    if "$src/bwrap" --cap-add CAP_SYS_ADMIN --ro-bind / / true 2>/dev/null; then
        die "bwrap takes a capability by name"
    fi
fi

mkdir -p "$(dirname "$out")"
install -m 0755 "$src/bwrap" "$out.tmp"
mv -f "$out.tmp" "$out"
echo "bubblewrap $BWRAP_VERSION $arch: $(stat -c %s "$out") bytes, sha256 $(sha256 "$out")"
rm -rf "$src"
