#!/usr/bin/env bash
# Builds the e2b SDK daemon (envd), unmodified, at its pin, and its attestation `<out>.manifest`.
#
#   scripts/guest/build-envd.sh --arch <aarch64|x86_64> --out <file> [--work <dir>] [--go <path>]
#
# Go never enters the Rust build: the daemon is an input of the tools drive like busybox, named by
# its digest. The manifest (envd_tag, envd_commit, envd_version, envd_sha256, go_version, goos,
# goarch; mode 0444) is what a drive build takes its --envd-version and --envd-commit from, and
# what a runner checks the drive's daemon against.
#
# Checks: the pinned Go toolchain is the one that runs (GOTOOLCHAIN=local; it may not fetch
# another); the tag names the pinned commit; the source declares the pinned version; the daemon is
# built with no cgo, no path and no version-control state of this machine, the commit as its
# reported build; it is a static ELF of the architecture. Neither the output nor its manifest may
# exist already, and a run that fails removes both.
#
# Options:
#   --work <dir>   where the source is fetched (default <out>.work)
#   --go <path>    the go binary (default: go on PATH)
set -euo pipefail
export LC_ALL=C

ENVD_REPOSITORY=https://github.com/e2b-dev/infra.git
ENVD_TAG=2026.21
ENVD_COMMIT=fe7bd8d15ecf67775096ee18a1f85340d635e7af
ENVD_VERSION=0.5.28
# The version the tag's packages/envd/go.mod requires.
GO_VERSION=go1.26.3

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=common.sh
. "$here/common.sh"

arch=
out=
work=
go=go
while [ $# -gt 0 ]; do
    case "$1" in
        --arch) arch=$2; shift 2 ;;
        --out) out=$2; shift 2 ;;
        --work) work=$2; shift 2 ;;
        --go) go=$2; shift 2 ;;
        -h | --help) sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 0 ;;
        *) die "unknown argument $1" ;;
    esac
done
[ -n "$arch" ] && [ -n "$out" ] || die "--arch and --out are required"
case "$arch" in
    x86_64) goarch=amd64; machine="X86-64" ;;
    aarch64) goarch=arm64; machine=AArch64 ;;
    *) die "no architecture $arch" ;;
esac
command -v "$go" >/dev/null || die "no go toolchain ($go)"
command -v git >/dev/null || die "git is required"

out_dir=$(dirname "$out")
mkdir -p "$out_dir"
out=$(cd "$out_dir" && pwd)/$(basename "$out")
[ ! -e "$out" ] && [ ! -L "$out" ] || die "$out exists; the daemon is never rebuilt over a published one"
[ ! -e "$out.manifest" ] && [ ! -L "$out.manifest" ] || die "$out.manifest exists"
work=${work:-$out.work}

# A run that fails leaves neither the daemon nor its manifest.
cleanup_partial() {
    local status=$?
    if [ "$status" != 0 ]; then
        rm -f "$out" "$out.tmp" "$out.manifest" "$out.manifest.tmp"
    fi
    return "$status"
}
trap cleanup_partial EXIT

# The pinned toolchain, and no other: GOTOOLCHAIN=local forbids a fetch.
export GOTOOLCHAIN=local
have_go=$("$go" env GOVERSION) || die "cannot read the go toolchain's version"
[ "$have_go" = "$GO_VERSION" ] || die "the go toolchain is $have_go; envd $ENVD_VERSION builds with $GO_VERSION"

# A shallow fetch of the tag into an empty repository.
src=$work/infra
rm -rf "$src"
mkdir -p "$src"
git -C "$src" init --quiet
git -C "$src" fetch --quiet --depth 1 "$ENVD_REPOSITORY" "refs/tags/$ENVD_TAG:refs/tags/$ENVD_TAG" \
    || die "cannot fetch $ENVD_TAG from $ENVD_REPOSITORY"
tagged=$(git -C "$src" rev-parse "refs/tags/$ENVD_TAG^{commit}") || die "the fetch holds no tag $ENVD_TAG"
[ "$tagged" = "$ENVD_COMMIT" ] || die "$ENVD_TAG names $tagged, not the pinned $ENVD_COMMIT"
git -C "$src" -c advice.detachedHead=false checkout --quiet --detach "$ENVD_COMMIT"
grep -qF "const Version = \"$ENVD_VERSION\"" "$src/packages/envd/pkg/version.go" \
    || die "packages/envd/pkg/version.go does not declare version $ENVD_VERSION"

# Built reproducibly: no cgo, no path and no version-control state of this machine, and the
# commit as the daemon's reported build.
(
    cd "$src/packages/envd"
    CGO_ENABLED=0 GOOS=linux GOARCH=$goarch GOFLAGS=-mod=readonly \
        "$go" build -trimpath -buildvcs=false -ldflags "-X=main.commitSHA=$ENVD_COMMIT -s -w" -o "$out.tmp" .
) || die "the envd build failed"

# The cgo check reads all of go's output: a grep that stops at its first match would let go die
# of SIGPIPE, which pipefail reports as a failure some callers read as no match.
"$go" version -m "$out.tmp" | grep $'\tCGO_ENABLED=0$' >/dev/null || die "the daemon was built with cgo"
is_static "$out.tmp" || die "the daemon is not a static ELF"
case "$(readelf -h "$out.tmp")" in
    *"Machine:"*"$machine"*) ;;
    *) die "the daemon is not an $arch ELF" ;;
esac

chmod 0555 "$out.tmp"
mv "$out.tmp" "$out"
{
    echo "envd_tag=$ENVD_TAG"
    echo "envd_commit=$ENVD_COMMIT"
    echo "envd_version=$ENVD_VERSION"
    echo "envd_sha256=$(sha256 "$out")"
    echo "go_version=$GO_VERSION"
    echo "goos=linux"
    echo "goarch=$goarch"
} >"$out.manifest.tmp"
chmod 0444 "$out.manifest.tmp"
mv "$out.manifest.tmp" "$out.manifest"
echo "build-envd: $out ($(stat -c %s "$out") bytes)"
cat "$out.manifest"
