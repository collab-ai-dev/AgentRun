#!/usr/bin/env bash
# Builds a Windows or macOS agent disk: a 64 MiB GPT image whose one FAT32 volume ARAGENT holds the
# agent and the desktop helper, under the disk and partition GUIDs fixed for the system, with its
# attestation `<disk>.manifest`. The agent's own disk writer lays the image out (the same files
# always make the same bytes); this script builds the two programs where they are not given, runs
# the writer on this machine, and checks the agent's wire version and the disk's digest.
#
#   scripts/guest/build-agent-disk.sh --system windows --out <disk> [--agent <exe> --helper <exe>]
#   scripts/guest/build-agent-disk.sh --system macos --out <disk> [--agent <bin> --helper <bin>]
#                                     [--sign-identity <identity>]
#
# Windows: the programs are cross-built for x86_64-pc-windows-gnu with the MinGW-w64 linker.
# macOS: the programs are built on a Mac for x86_64-apple-darwin (a macOS guest runs on an Intel
# host). A shipped macOS agent is signed with the builder's certificate, whose key stays outside the
# repository: --sign-identity names it in this Mac's keychain, and the agent and the helper are
# signed (identifier run.agent.agentrun-agent-macos for the agent, hardened runtime, timestamp)
# before the disk is written, since the disk's digest covers their bytes. Without it the disk holds
# unsigned programs, which an image's privacy grants do not name.
set -euo pipefail
export LC_ALL=C

WIRE_PREFIX=agentrun-agent-wire-version=
WINDOWS_TARGET=x86_64-pc-windows-gnu
MACOS_TARGET=x86_64-apple-darwin
MACOS_IDENTIFIER=run.agent.agentrun-agent-macos

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)
# shellcheck source=common.sh
. "$here/common.sh"

system=
out=
agent=
helper=
identity=
while [ $# -gt 0 ]; do
    case "$1" in
        --system) system=$2; shift 2 ;;
        --out) out=$2; shift 2 ;;
        --agent) agent=$2; shift 2 ;;
        --helper) helper=$2; shift 2 ;;
        --sign-identity) identity=$2; shift 2 ;;
        *) die "unknown argument $1" ;;
    esac
done
[ -n "$system" ] && [ -n "$out" ] || die "--system and --out are required"
mkdir -p "$(dirname "$out")"
out=$(cd "$(dirname "$out")" && pwd)/$(basename "$out")
target_dir=${CARGO_TARGET_DIR:-$out.work/target}

case "$system" in
    windows)
        package=agentrun-windows-agent
        writer=agentrun-agent-windows
        if [ -z "$agent" ] || [ -z "$helper" ]; then
            command -v x86_64-w64-mingw32-gcc >/dev/null \
                || die "no x86_64-w64-mingw32-gcc (install the MinGW-w64 cross compiler)"
            (cd "$repo" && CARGO_TARGET_DIR=$target_dir \
                CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
                cargo build --locked --release --target "$WINDOWS_TARGET" \
                -p agentrun-windows-agent -p agentrun-windows-desktop) \
                || die "cannot cross-build the Windows programs"
            agent=${agent:-$target_dir/$WINDOWS_TARGET/release/agentrun-agent-windows.exe}
            helper=${helper:-$target_dir/$WINDOWS_TARGET/release/agentrun-desktop-windows.exe}
        fi
        for file in "$agent" "$helper"; do
            [ -f "$file" ] || die "no $file"
            head -c 2 "$file" | grep -q '^MZ' || die "$file is not a Windows executable"
        done
        [ -z "$identity" ] || die "--sign-identity signs a macOS agent only"
        ;;
    macos)
        package=agentrun-macos-agent
        writer=agentrun-agent-macos
        if [ -z "$agent" ] || [ -z "$helper" ]; then
            [ "$(uname -s)" = Darwin ] || die "the macOS programs build on a Mac only"
            (cd "$repo" && CARGO_TARGET_DIR=$target_dir \
                cargo build --locked --release --target "$MACOS_TARGET" \
                -p agentrun-macos-agent -p agentrun-macos-desktop) \
                || die "cannot build the macOS programs (rustup target add $MACOS_TARGET)"
            agent=${agent:-$target_dir/$MACOS_TARGET/release/agentrun-agent-macos}
            helper=${helper:-$target_dir/$MACOS_TARGET/release/agentrun-desktop-macos}
        fi
        for file in "$agent" "$helper"; do
            [ -f "$file" ] || die "no $file"
            case "$(head -c 4 "$file" | od -An -tx1 | tr -d ' \n')" in
                cffaedfe | cafebabe) ;;
                *) die "$file is not a Mach-O executable" ;;
            esac
        done
        if [ -n "$identity" ]; then
            command -v codesign >/dev/null || die "signing needs codesign (a Mac)"
            staged=$out.work/signed
            mkdir -p "$staged"
            cp -f "$agent" "$staged/agentrun-agent-macos"
            cp -f "$helper" "$staged/agentrun-desktop-macos"
            codesign --force --sign "$identity" --identifier "$MACOS_IDENTIFIER" --options runtime \
                --timestamp "$staged/agentrun-agent-macos" || die "cannot sign the agent"
            codesign --force --sign "$identity" --options runtime --timestamp \
                "$staged/agentrun-desktop-macos" || die "cannot sign the helper"
            agent=$staged/agentrun-agent-macos
            helper=$staged/agentrun-desktop-macos
        else
            echo "build-agent-disk: the macOS programs are unsigned (no --sign-identity)" >&2
        fi
        ;;
    *) die "no system $system" ;;
esac

grep -aoE "${WIRE_PREFIX}[0-9]+\.[0-9]+;" "$agent" | sort -u >"$out.wire" || true
[ "$(grep -c . "$out.wire")" = 1 ] || die "the agent carries no single wire version line"
wire=$(sed -e "s/^$WIRE_PREFIX//" -e 's/;$//' "$out.wire")
rm -f "$out.wire"

# The writer, built for this machine.
rm -f "$out"
(cd "$repo" && CARGO_TARGET_DIR=$target_dir cargo run --locked --release -q -p "$package" --bin "$writer" -- \
    --agent-disk "$out" "$agent" "$helper") || die "the disk writer failed"
attestation=$out.manifest
[ -f "$attestation" ] || attestation=$out.attestation
grep -qxF "agent_wire_version=$wire" "$attestation" \
    || die "the attestation's wire version is not the agent's $wire"
grep -qxF "disk_sha256=$(sha256 "$out")" "$attestation" || die "the attestation's digest is not the disk's"
[ "$attestation" = "$out.manifest" ] || cp -f "$attestation" "$out.manifest"
chmod 0444 "$out"
echo "build-agent-disk: $out ($(wc -c <"$out" | tr -d ' ') bytes)"
cat "$out.manifest"
