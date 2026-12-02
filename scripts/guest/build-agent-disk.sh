#!/usr/bin/env bash
# Builds a Windows agent disk: a 64 MiB GPT image whose one FAT32 volume ARAGENT holds the agent
# and the desktop helper, under the disk and partition GUIDs fixed for Windows, with its
# attestation. The Windows agent's own disk writer lays the image out (the same files always make
# the same bytes); this script cross-builds the two programs where they are not given, runs the
# writer on this machine, checks the agent's wire version against the bytes it carries, and writes
# the attestation beside the disk as `<disk>.manifest` too.
#
#   scripts/guest/build-agent-disk.sh --system windows --out <disk> [--agent <exe> --helper <exe>]
#
# A macOS agent disk is refused: its agent must be signed with a certificate whose key the builder
# keeps outside the repository, and its image's privacy grants name that signature.
set -euo pipefail
export LC_ALL=C

WIRE_PREFIX=agentrun-agent-wire-version=
WINDOWS_TARGET=x86_64-pc-windows-gnu

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)
# shellcheck source=common.sh
. "$here/common.sh"

system=
out=
agent=
helper=
while [ $# -gt 0 ]; do
    case "$1" in
        --system) system=$2; shift 2 ;;
        --out) out=$2; shift 2 ;;
        --agent) agent=$2; shift 2 ;;
        --helper) helper=$2; shift 2 ;;
        *) die "unknown argument $1" ;;
    esac
done
[ -n "$system" ] && [ -n "$out" ] || die "--system and --out are required"
case "$system" in
    windows) ;;
    macos) die "a macOS agent disk needs the agent signed with the builder's own certificate" ;;
    *) die "no system $system" ;;
esac
mkdir -p "$(dirname "$out")"
out=$(cd "$(dirname "$out")" && pwd)/$(basename "$out")
target_dir=${CARGO_TARGET_DIR:-$out.work/target}

if [ -z "$agent" ] || [ -z "$helper" ]; then
    command -v x86_64-w64-mingw32-gcc >/dev/null || die "no x86_64-w64-mingw32-gcc (install the MinGW-w64 cross compiler)"
    (cd "$repo" && CARGO_TARGET_DIR=$target_dir \
        CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
        cargo build --locked --release --target "$WINDOWS_TARGET" \
        -p agentrun-windows-agent -p agentrun-windows-desktop) || die "cannot cross-build the Windows programs"
    agent=${agent:-$target_dir/$WINDOWS_TARGET/release/agentrun-agent-windows.exe}
    helper=${helper:-$target_dir/$WINDOWS_TARGET/release/agentrun-desktop-windows.exe}
fi
for file in "$agent" "$helper"; do
    [ -f "$file" ] || die "no $file"
    head -c 2 "$file" | grep -q '^MZ' || die "$file is not a Windows executable"
done
grep -aoE "${WIRE_PREFIX}[0-9]+\.[0-9]+;" "$agent" | sort -u >"$out.wire" || true
[ "$(grep -c . "$out.wire")" = 1 ] || die "the agent carries no single wire version line"
wire=$(sed -e "s/^$WIRE_PREFIX//" -e 's/;$//' "$out.wire")
rm -f "$out.wire"

# The writer, built for this machine.
(cd "$repo" && CARGO_TARGET_DIR=$target_dir cargo run --locked --release -q -p agentrun-windows-agent -- \
    --agent-disk "$out" "$agent" "$helper") || die "the disk writer failed"
grep -qxF "agent_wire_version=$wire" "$out.attestation" \
    || die "the attestation's wire version is not the agent's $wire"
grep -qxF "disk_sha256=$(sha256 "$out")" "$out.attestation" || die "the attestation's digest is not the disk's"
chmod 0444 "$out"
cp -f "$out.attestation" "$out.manifest"
echo "build-agent-disk: $out ($(stat -c %s "$out") bytes)"
cat "$out.manifest"
