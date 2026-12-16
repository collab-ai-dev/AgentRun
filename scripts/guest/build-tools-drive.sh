#!/usr/bin/env bash
# Builds a Linux tools drive and its attestation `<image>.manifest`.
#
#   scripts/guest/build-tools-drive.sh --arch <aarch64|x86_64> --out <image> [options]
#
# The drive is a read-only EROFS image, uncompressed, in 4096-byte blocks, file data never
# inlined, padded with zeros to whole 2 MiB; every entry is root's, every time 0 and the UUID
# fixed, so the same inputs give the same bytes. Its tree:
#
#   /agentrun/init                      scripts/guest/init.sh
#   /agentrun/bin/busybox               and its links sh mount umount mkdir rmdir pivot_root cat rm ln
#   /agentrun/bin/agentrun-agent        the static musl agent, `guest-agent` profile
#   /agentrun/bin/bwrap                 static bubblewrap with the capability shim (optional)
#   /agentrun/bin/envd                  the SDK daemon, where given
#   /agentrun/bin/agentrun-sentry       the sentry, where given: the name the agent looks for
#   /agentrun/bin/agentrun-sentry-oci   the OCI runtime, which finds the sentry beside itself
#   /dev /proc /sys /mnt/root /mnt/disk /mnt/lower   empty mount points
#
# Checks: every binary is a static ELF of the architecture (an INTERP header refuses the build);
# the busybox has every applet the init runs; the agent's wire version line is read from its
# bytes; mkfs.erofs is 1.9.4 or later; fsck.erofs passes.
#
# Options (a missing binary is built: the agent with cargo, busybox and bubblewrap with their
# scripts):
#   --agent <file> --busybox <file> --bwrap <file> | --no-bwrap
#   --envd <file> --envd-version <v> --envd-commit <c>
#   --sentry <file> --sentry-revision <r> [--sentry-oci <file>]
#   --tools-version <major.minor.patch>   (default 2.6.0)
#   --label <label>                       (default agentrun-tools; at most 15 bytes)
#   --work <dir>                          (default <out>.work)
#   --mkfs-erofs <path> --fsck-erofs <path>
set -euo pipefail
export LC_ALL=C

TOOLS_VERSION=2.6.0
UUID=00000000-0000-4000-8000-000000000000
BLOCK=4096
ALIGN=2097152
LINKS="sh mount umount mkdir rmdir pivot_root cat rm ln"
INIT_APPLETS="$LINKS chmod"
WIRE_PREFIX=agentrun-agent-wire-version=

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)
# shellcheck source=common.sh
. "$here/common.sh"

arch=
out=
agent=
busybox=
bwrap=
with_bwrap=1
envd=
envd_version=
envd_commit=
sentry=
sentry_revision=
sentry_oci=
tools_version=$TOOLS_VERSION
label=agentrun-tools
work=
mkfs=mkfs.erofs
fsck=fsck.erofs
while [ $# -gt 0 ]; do
    case "$1" in
        --arch) arch=$2; shift 2 ;;
        --out) out=$2; shift 2 ;;
        --agent) agent=$2; shift 2 ;;
        --busybox) busybox=$2; shift 2 ;;
        --bwrap) bwrap=$2; shift 2 ;;
        --no-bwrap) with_bwrap=0; shift ;;
        --envd) envd=$2; shift 2 ;;
        --envd-version) envd_version=$2; shift 2 ;;
        --envd-commit) envd_commit=$2; shift 2 ;;
        --sentry) sentry=$2; shift 2 ;;
        --sentry-revision) sentry_revision=$2; shift 2 ;;
        --sentry-oci) sentry_oci=$2; shift 2 ;;
        --tools-version) tools_version=$2; shift 2 ;;
        --label) label=$2; shift 2 ;;
        --work) work=$2; shift 2 ;;
        --mkfs-erofs) mkfs=$2; shift 2 ;;
        --fsck-erofs) fsck=$2; shift 2 ;;
        -h | --help) sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 0 ;;
        *) die "unknown argument $1" ;;
    esac
done
[ -n "$arch" ] && [ -n "$out" ] || die "--arch and --out are required"
case "$arch" in
    aarch64) machine=AArch64 ;;
    x86_64) machine="X86-64" ;;
    *) die "no architecture $arch" ;;
esac
[ "${#label}" -le 15 ] || die "the label $label is longer than 15 bytes"
[ -z "$envd" ] || { [ -n "$envd_version" ] && [ -n "$envd_commit" ]; } \
    || die "--envd needs --envd-version and --envd-commit"
[ -z "$sentry" ] || [ -n "$sentry_revision" ] || die "--sentry needs --sentry-revision"
[ -z "$sentry_oci" ] || [ -n "$sentry" ] || die "--sentry-oci needs --sentry"

# mkfs.erofs 1.9.4 or later.
erofs_version=$("$mkfs" --version 2>&1 | head -n1 | grep -oE '[0-9]+(\.[0-9]+)+' | head -n1 || true)
[ -n "$erofs_version" ] || die "cannot read the version of $mkfs"
lowest=$(printf '%s\n1.9.4\n' "$erofs_version" | sort -V | head -n1)
[ "$lowest" = 1.9.4 ] || die "mkfs.erofs is $erofs_version; the drive needs 1.9.4 or later"

out_dir=$(dirname "$out")
mkdir -p "$out_dir"
out=$(cd "$out_dir" && pwd)/$(basename "$out")
work=${work:-$out.work}
mkdir -p "$work"
work=$(cd "$work" && pwd)

# The binaries, built where not given.
if [ -z "$agent" ]; then
    target_dir=${CARGO_TARGET_DIR:-$work/target}
    # Another architecture's musl target links through its GNU cross compiler.
    linker_var=CARGO_TARGET_$(echo "$arch" | tr '[:lower:]' '[:upper:]')_UNKNOWN_LINUX_MUSL_LINKER
    if [ "$arch" != "$(uname -m)" ] && [ -z "${!linker_var:-}" ]; then
        export "$linker_var=$arch-linux-gnu-gcc"
    fi
    (cd "$repo" && CARGO_TARGET_DIR=$target_dir cargo build --locked --profile guest-agent \
        --target "$arch-unknown-linux-musl" -p agentrun-linux-agent --bin agentrun-agent) \
        || die "cannot build the agent"
    agent=$target_dir/$arch-unknown-linux-musl/guest-agent/agentrun-agent
fi
if [ -z "$busybox" ]; then
    busybox=$work/busybox
    "$here/build-busybox.sh" --arch "$arch" --work "$work/src" --out "$busybox"
fi
if [ "$with_bwrap" = 1 ] && [ -z "$bwrap" ]; then
    bwrap=$work/bwrap
    "$here/build-bubblewrap.sh" --arch "$arch" --work "$work/src" --out "$bwrap"
fi

check_binary() {
    local name=$1 file=$2
    [ -f "$file" ] || die "no $name at $file"
    is_static "$file" || die "$name ($file) is not a static ELF"
    case "$(readelf -h "$file")" in
        *"Machine:"*"$machine"*) ;;
        *) die "$name ($file) is not an $arch ELF" ;;
    esac
}
check_binary agentrun-agent "$agent"
check_binary busybox "$busybox"
[ -z "$bwrap" ] || check_binary bwrap "$bwrap"
[ -z "$envd" ] || check_binary envd "$envd"
[ -z "$sentry" ] || check_binary sentry "$sentry"
[ -z "$sentry_oci" ] || check_binary sentry-oci "$sentry_oci"

# The busybox has every applet the init runs: its own list where it runs here, else the names in
# its applet table.
if [ "$arch" = "$(uname -m)" ]; then
    "$busybox" --list >"$work/applets"
else
    tr '\0' '\n' <"$busybox" >"$work/applets"
fi
missing=
for applet in $INIT_APPLETS; do
    grep -qxF "$applet" "$work/applets" || missing="$missing $applet"
done
[ -z "$missing" ] || die "the busybox lacks the applets$missing"

# The agent's wire version, read from its bytes.
grep -aoE "${WIRE_PREFIX}[0-9]+\.[0-9]+;" "$agent" | sort -u >"$work/wire" || true
[ "$(grep -c . "$work/wire")" = 1 ] || die "the agent carries no single wire version line"
wire=$(sed -e "s/^$WIRE_PREFIX//" -e 's/;$//' "$work/wire")

# The tree.
stage=$work/tree
rm -rf "$stage"
mkdir -p "$stage/agentrun/bin" "$stage/dev" "$stage/proc" "$stage/sys" \
    "$stage/mnt/root" "$stage/mnt/disk" "$stage/mnt/lower"
install -m 0755 "$here/init.sh" "$stage/agentrun/init"
install -m 0755 "$busybox" "$stage/agentrun/bin/busybox"
for link in $LINKS; do
    ln -s busybox "$stage/agentrun/bin/$link"
done
install -m 0755 "$agent" "$stage/agentrun/bin/agentrun-agent"
[ -z "$bwrap" ] || install -m 0755 "$bwrap" "$stage/agentrun/bin/bwrap"
[ -z "$envd" ] || install -m 0755 "$envd" "$stage/agentrun/bin/envd"
[ -z "$sentry" ] || install -m 0755 "$sentry" "$stage/agentrun/bin/agentrun-sentry"
[ -z "$sentry_oci" ] || install -m 0755 "$sentry_oci" "$stage/agentrun/bin/agentrun-sentry-oci"
find "$stage" -type d -exec chmod 0755 {} +

# The image.
rm -f "$out.tmp"
"$mkfs" -b "$BLOCK" -T0 --all-root -U "$UUID" -E noinline_data -L "$label" "$out.tmp" "$stage" >"$work/mkfs.log" \
    || die "mkfs.erofs failed (see $work/mkfs.log)"
size=$(stat -c %s "$out.tmp")
truncate -s $(((size + ALIGN - 1) / ALIGN * ALIGN)) "$out.tmp"
"$fsck" "$out.tmp" >"$work/fsck.log" 2>&1 || die "fsck.erofs refuses the image (see $work/fsck.log)"
chmod 0444 "$out.tmp"
mv -f "$out.tmp" "$out"

# The attestation.
digest_or_none() {
    if [ -n "$1" ]; then sha256 "$1"; else echo none; fi
}
{
    echo "format=tools-erofs"
    echo "schema_version=1"
    echo "tools_version=$tools_version"
    echo "guest_roots=overlay-layers"
    echo "guest_init=/agentrun/init"
    echo "guest_tools=/run/agentrun-tools"
    echo "agent_wire_version=$wire"
    echo "tools_sha256=$(sha256 "$out")"
    echo "busybox_sha256=$(sha256 "$busybox")"
    echo "agent_sha256=$(sha256 "$agent")"
    echo "guest_init_sha256=$(sha256 "$here/init.sh")"
    if [ -n "$envd" ]; then
        echo "envd_sha256=$(sha256 "$envd")"
        echo "guest_envd=/run/agentrun-tools/bin/envd"
        echo "envd_version=$envd_version"
        echo "envd_commit=$envd_commit"
    else
        echo "envd_sha256=none"
    fi
    if [ -n "$sentry" ]; then
        echo "sentry_sha256=$(sha256 "$sentry")"
        [ -z "$sentry_oci" ] || echo "sentry_oci_sha256=$(sha256 "$sentry_oci")"
        echo "sentry_revision=$sentry_revision"
    fi
    echo "arch=$arch"
    echo "bwrap_sha256=$(digest_or_none "$bwrap")"
    echo "label=$label"
    echo "size_bytes=$(stat -c %s "$out")"
} >"$out.manifest.tmp"
mv -f "$out.manifest.tmp" "$out.manifest"
echo "build-tools-drive: $out ($(stat -c %s "$out") bytes)"
cat "$out.manifest"
