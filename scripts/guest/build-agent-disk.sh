#!/usr/bin/env bash
# Builds a Windows or macOS agent disk: a 64 MiB GPT image whose one FAT32 volume ARAGENT holds the
# agent and the desktop helper, under the disk and partition GUIDs fixed for the system, with its
# attestation `<disk>.manifest`. The agent's own disk writer lays the image out (the same files
# always make the same bytes); this script builds the two programs where they are not given, runs
# the writer on this machine, and checks the agent's wire version and the disk's digest.
#
#   scripts/guest/build-agent-disk.sh --system windows --out <disk> [--agent <exe> --helper <exe>]
#   scripts/guest/build-agent-disk.sh --system macos --out <disk> [--agent <bin> --helper <bin>]
#                                     --signing-key <pem> --signing-cert <pem> --rcodesign <binary>
#                                     [--same-signer-as <earlier disk>.manifest]
#
# Windows: the programs are cross-built for x86_64-pc-windows-gnu with the MinGW-w64 linker.
# macOS: the programs are built on a Mac for x86_64-apple-darwin (a macOS guest runs on an Intel
# host), and may be given to this script on Linux. The agent is signed here with the builder's own
# certificate, whose key stays outside the repository, by rcodesign (apple-codesign), which needs no
# Mac, no Apple account and no network. An image's privacy grants name the agent's identifier and
# that certificate, so they hold for every agent it signs; a lost key means a new image. A key and a
# certificate are made once with
#
#   openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -keyout key.pem -out cert.pem \
#     -subj "/CN=agentrun guest agent" -addext "basicConstraints=critical,CA:false" \
#     -addext "keyUsage=critical,digitalSignature" -addext "extendedKeyUsage=critical,codeSigning"
#
# The disk's writer reads the requirement back from the signed agent, refuses one that names no
# certificate, and puts it in the attestation as agent_requirement. --same-signer-as refuses a disk
# whose agent the grants of an earlier disk's images would not name. The helper is signed ad hoc:
# the agent starts it, and no grant names it.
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
signing_key=
signing_cert=
rcodesign=
same_signer_as=
while [ $# -gt 0 ]; do
    case "$1" in
        --system) system=$2; shift 2 ;;
        --out) out=$2; shift 2 ;;
        --agent) agent=$2; shift 2 ;;
        --helper) helper=$2; shift 2 ;;
        --signing-key) signing_key=$2; shift 2 ;;
        --signing-cert) signing_cert=$2; shift 2 ;;
        --rcodesign) rcodesign=$2; shift 2 ;;
        --same-signer-as) same_signer_as=$2; shift 2 ;;
        *) die "unknown argument $1" ;;
    esac
done
[ -n "$system" ] && [ -n "$out" ] || die "--system and --out are required"
if [ "$system" = macos ]; then
    [ -n "$signing_key" ] && [ -n "$signing_cert" ] && [ -n "$rcodesign" ] \
        || die "a macOS agent is signed here: give --signing-key, --signing-cert and --rcodesign"
    [ -f "$signing_key" ] && [ -f "$signing_cert" ] || die "the signing key and the certificate are files"
    command -v "$rcodesign" >/dev/null || die "no program $rcodesign"
    [ -z "$same_signer_as" ] || grep -q '^agent_requirement=' "$same_signer_as" \
        || die "$same_signer_as names no agent_requirement"
else
    [ -z "$signing_key$signing_cert$rcodesign$same_signer_as" ] || die "only a macOS agent is signed"
fi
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
        staged=$out.work/signed
        mkdir -p "$staged"
        # Before the disk is written: its digest covers their bytes.
        "$rcodesign" sign --pem-file "$signing_key" --pem-file "$signing_cert" \
            --binary-identifier "$MACOS_IDENTIFIER" --timestamp-url none \
            "$agent" "$staged/agentrun-agent-macos" >"$out.work/sign.log" 2>&1 \
            || die "cannot sign the agent: $(tail -n 2 "$out.work/sign.log" | tr '\n' ' ')"
        "$rcodesign" sign --timestamp-url none "$helper" "$staged/agentrun-desktop-macos" \
            >"$out.work/sign.log" 2>&1 \
            || die "cannot sign the helper: $(tail -n 2 "$out.work/sign.log" | tr '\n' ' ')"
        agent=$staged/agentrun-agent-macos
        helper=$staged/agentrun-desktop-macos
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
if [ -n "$same_signer_as" ] \
    && ! grep -qxF "$(grep '^agent_requirement=' "$same_signer_as")" "$attestation"; then
    die "the images prepared with $same_signer_as grant nothing to this agent: another certificate signed it"
fi
[ "$attestation" = "$out.manifest" ] || cp -f "$attestation" "$out.manifest"
chmod 0444 "$out"
echo "build-agent-disk: $out ($(wc -c <"$out" | tr -d ' ') bytes)"
cat "$out.manifest"
