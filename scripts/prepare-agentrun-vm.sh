#!/usr/bin/env bash
# Prepares the immutable runtime on a remote test machine from this checkout, and prints the path
# of the remote runtime profile.
#
# usage: scripts/prepare-agentrun-vm.sh [--profile FILE] [--timeout SECS]
#
# The machine profile (default .env; checked first by `scripts/agentrun-env.sh check --remote`)
# names the machine and where its runtime goes:
#   AGENTRUN_REMOTE_HOST           the ssh destination (required)
#   AGENTRUN_REMOTE_CHECKOUT       the remote checkout this work is synced into (required)
#   AGENTRUN_REMOTE_SSH_OPTIONS    extra ssh options, split on spaces (`-6` for a host reached over
#                                  IPv6 alone); they come before the defaults `-o BatchMode=yes
#                                  -o ConnectTimeout=10`, so an `-o` of the profile wins
#   AGENTRUN_REMOTE_VMM_DIR        Firecracker install directory (default <checkout>/../bin)
#   AGENTRUN_REMOTE_KERNEL_DIR     kernel install directory (default <checkout>/../kernels)
#   AGENTRUN_REMOTE_RUNTIME_DIR    runtime profile directory (default <checkout>/../runtime)
#   AGENTRUN_REMOTE_KERNEL_SOURCE  a remote kernel clone to clone the pin from (optional)
#   AGENTRUN_REMOTE_NODE_CONFIG    a remote node file to move onto the pair (optional)
#   AGENTRUN_KERNEL_TAG, AGENTRUN_KERNEL_COMMIT   the kernel pin (default: build-kernel.sh's; a PVM host
#                                  takes the pinned PVM kernel and neither of them)
# and the values the remote profile carries, as the remote sees them: AGENTRUN_TOOLS ROOTFS
# BUSYBOX PROBE_V4 PROBE_V6 DNS_RESOLVER SCRATCH CONFIG DATA_DIR ARTIFACT_ROOT ENDPOINT TEMPLATE
# ADMIN_TOKEN_FILE CONTROL_TOKEN_FILE TENANT_TOKEN_FILE.
#
# Before it prepares anything it waits (up to --timeout, default 600 s, polling every 5 s) for the
# remote checkout to actually hold this work: the scripts it runs byte-identical on both sides, and the
# remote's own computed Firecracker source digest equal to the local one. A sync that looked
# finished while the remote tree still held older scripts is caught here.
set -euo pipefail
export LC_ALL=C

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
tree_root=$(cd "$here/.." && pwd)
NAME=prepare-agentrun-vm
SYNCED="scripts/install-firecracker-build.sh scripts/prepare-agentrun-runtime.sh
scripts/acceptance-lib.sh scripts/guest/build-kernel.sh scripts/guest/pvm-source.sh"

say() { echo "$NAME: $*" >&2; }
fail() { echo "$NAME: $*" >&2; exit 1; }
usage() { sed -n '/^# usage:/,/^# *$/p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2; }

profile=$tree_root/.env
timeout=600
while [ $# -gt 0 ]; do
    [ $# -ge 2 ] || usage
    case "$1" in
        --profile) profile=$2 ;;
        --timeout) timeout=$2 ;;
        *) say "unknown argument $1"; usage ;;
    esac
    shift 2
done
[[ "$timeout" =~ ^[0-9]+$ ]] || usage
[ -f "$profile" ] || fail "no machine profile $profile"
set -a
# shellcheck disable=SC1090
. "$profile"
set +a
AGENTRUN_ENV_FILE=$profile "$here/agentrun-env.sh" check --remote >&2 || fail "the machine profile $profile does not check"

host=${AGENTRUN_REMOTE_HOST:?the profile names no AGENTRUN_REMOTE_HOST}
checkout=${AGENTRUN_REMOTE_CHECKOUT:?the profile names no AGENTRUN_REMOTE_CHECKOUT}
round=${checkout%/}
round=${round%/*}
read -r -a ssh_options <<<"${AGENTRUN_REMOTE_SSH_OPTIONS:-}"
# Unattended: a host that asks for a password or a host key fails at once instead of waiting on a
# prompt, and a host that does not answer fails each poll within ten seconds.
ssh_options+=(-o BatchMode=yes -o ConnectTimeout=10)
remote() { ssh "${ssh_options[@]}" "$host" "cd $(printf %q "$checkout") && $1"; }
pin() { sed -n "s/^$1=//p" "$tree_root/scripts/guest/build-kernel.sh" | head -1; }
kernel_tag=${AGENTRUN_KERNEL_TAG:-$(pin AL_TAG)}
kernel_commit=${AGENTRUN_KERNEL_COMMIT:-$(pin AL_COMMIT)}

# What the remote must hold: these scripts, byte for byte, and this Firecracker source.
local_sums=$(cd "$tree_root" && for file in $SYNCED; do printf '%s  %s\n' "$(sha256sum "$file" | cut -d' ' -f1)" "$file"; done)
local_digest=$("$here/install-firecracker-build.sh" --source-digest) || fail "cannot compute the local Firecracker source digest"
deadline=$((SECONDS + timeout))
while :; do
    remote_sums=$(remote "sha256sum $(echo $SYNCED)" 2>/dev/null | sed 's/ \*/  /') || remote_sums=
    if [ "$remote_sums" = "$local_sums" ]; then
        remote_digest=$(remote "scripts/install-firecracker-build.sh --source-digest" 2>/dev/null | tail -1) || remote_digest=
        [ "$remote_digest" != "$local_digest" ] || break
        why="its Firecracker source digest is ${remote_digest:-unreadable}, not $local_digest"
    else
        why="its scripts differ from this checkout's"
    fi
    ((SECONDS < deadline)) || fail "$host:$checkout does not hold this work after ${timeout} s: $why"
    say "waiting for $host:$checkout to hold this work ($why)"
    sleep 5
done

# Every value quoted for the remote shell.
args=(--firecracker-install-dir "${AGENTRUN_REMOTE_VMM_DIR:-$round/bin}"
    --kernel-install-dir "${AGENTRUN_REMOTE_KERNEL_DIR:-$round/kernels}"
    --runtime-dir "${AGENTRUN_REMOTE_RUNTIME_DIR:-$round/runtime}")
# A PVM host takes the pinned PVM kernel, and no other.
remote "test -d /sys/module/kvm_pvm" \
    || args+=(--kernel-version 6.18 --kernel-tag "$kernel_tag" --kernel-commit "$kernel_commit")
[ -z "${AGENTRUN_REMOTE_KERNEL_SOURCE:-}" ] || args+=(--kernel-source-dir "$AGENTRUN_REMOTE_KERNEL_SOURCE")
[ -z "${AGENTRUN_REMOTE_NODE_CONFIG:-}" ] || args+=(--node-config "$AGENTRUN_REMOTE_NODE_CONFIG")
for pair in tools:TOOLS rootfs:ROOTFS busybox:BUSYBOX probe-v4:PROBE_V4 probe-v6:PROBE_V6 \
    dns-resolver:DNS_RESOLVER scratch:SCRATCH config:CONFIG data-dir:DATA_DIR \
    artifact-root:ARTIFACT_ROOT endpoint:ENDPOINT template:TEMPLATE \
    admin-token-file:ADMIN_TOKEN_FILE control-token-file:CONTROL_TOKEN_FILE \
    tenant-token-file:TENANT_TOKEN_FILE; do
    key=AGENTRUN_${pair#*:}
    args+=("--${pair%%:*}" "${!key:-}")
done
command=scripts/prepare-agentrun-runtime.sh
for arg in "${args[@]}"; do
    command+=" $(printf %q "$arg")"
done
remote_profile=$(remote "$command" | tail -1) || fail "prepare-agentrun-runtime.sh failed on $host"
[ -n "$remote_profile" ] || fail "prepare-agentrun-runtime.sh printed no profile on $host"
echo "$remote_profile"
