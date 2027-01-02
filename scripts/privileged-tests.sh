#!/usr/bin/env bash
# The privileged Linux suites: every test that needs root or a kernel feature (ublk,
# userfaultfd, nf_tables and network namespaces, cgroup v2, clone3 into a cgroup with Landlock,
# EROFS mounts, the host probes), built as the calling user and run as root through
# `sudo` (a cargo runner), so the build tree never holds a file root owns.
#
# Usage: scripts/privileged-tests.sh [--allow-skips]
#
# Each of these tests skips itself, printing "skipped:" and why, where its
# kernel feature, device or tool is missing. On a host qualified to run them none may skip: a
# skip fails the run. With --allow-skips, those that scripts/runner-skips.tsv lists by their suite and
# their text pass, and any other still fails: a runner that lost a kernel module would else run less
# each month and stay green. The last lines list every suite's result.
#
# A suite that has not ended after AGENTRUN_SUITE_BOUND_SECS (900, its build included) ends the run: its
# processes, their kernel stacks and the kernel's last messages are printed, and no later suite runs, since
# a process that the kernel does not let go may hold what the next one needs.
#
# Environment: CARGO_TARGET_DIR and the usual cargo variables are passed through, and so is every
# AGENTRUN_ variable of the tests: AGENTRUN_FIRECRACKER_BINARY, _KERNEL, _ROOTFS and _MMIO,
# AGENTRUN_CLOUD_HYPERVISOR_BINARY, _KERNEL, _ROOTFS and _CMDLINE, and AGENTRUN_TEST_STATIC_BINARY.
# Where a _ROOTFS variable is unset, the VMM binary tests build their proof guest's root image
# themselves with scripts/guest/build-proof-image.sh (a musl C compiler, mke2fs, mksquashfs), and
# skip only where those tools are missing.
set -euo pipefail
export LC_ALL=C

allow_skips=0
case "${1:-}" in
    --allow-skips) allow_skips=1 ;;
    "") ;;
    *) echo "usage: $0 [--allow-skips]" >&2; exit 2 ;;
esac

fail() {
    echo "privileged-tests: $*" >&2
    exit 1
}

[ "$(uname -s)" = Linux ] || fail "the privileged suites run on Linux only"
command -v cargo >/dev/null 2>&1 || fail "cargo is not on PATH"
sudo -n true 2>/dev/null || fail "sudo must run without a password"

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$here/.."

host="$(rustc -vV | sed -n 's/^host: //p')"
[ -n "$host" ] || fail "cannot read the host triple from rustc"
# The runner: sudo, then env with the tests' own variables (sudo may refuse to keep the caller's
# environment whole).
words=("\"sudo\"" "\"-n\"" "\"/usr/bin/env\"")
while IFS= read -r name; do
    value="${!name}"
    value="${value//\\/\\\\}"
    value="${value//\"/\\\"}"
    words+=("\"$name=$value\"")
done < <(compgen -e | grep -E '^(AGENTRUN_|RUST_BACKTRACE$|RUST_LOG$|TMPDIR$)' || true)
runner="target.${host}.runner=[$(IFS=,; echo "${words[*]}")]"

# Each suite: a package, the cargo test target that holds its privileged tests, and a test name
# filter (empty for every test of the target).
suites=(
    "agentrun-net|--test kernel|"
    "agentrun-net|--test hub_start|"
    "agentrun-net|--test direct|"
    "agentrun-ublk|--test device|"
    "agentrun-ublk|--test broken_ring|"
    "agentrun-ublk|--test block_slots|"
    "agentrun-ublk|--test requests|"
    "agentrun-ublk|--test recovery|"
    "agentrun-uffd-sys|--lib|"
    "agentrun-pager|--test paging|"
    "agentrun-pager|--test guest|"
    "agentrun-vmm-driver|--test cgroup|"
    "agentrun-vmm-firecracker|--test spawn|"
    "agentrun-vmm-firecracker|--test binary|"
    "agentrun-vmm-cloud-hypervisor|--test spawn|"
    "agentrun-vmm-cloud-hypervisor|--test binary|"
    "agentrun-vmm-cloud-hypervisor|--test resize_proof|real::"
    "agentrun-egress|--test interception|"
    "agentrun-egress|--test export_nfs|"
    "agentrun-mount-server|--test kernel|"
    "agentrun-dp-ingress|--test vanished|"
    "agentrun-image-builder|--lib|kernel"
    "agentrun-image-builder|--lib|an_image_of_a_recipe_passes_fsck_and_mounts"
    "agentrun-image-tools|--lib|the_kernel_and_fsck_read_a_templates_images"
    "agentrun-image-tools|--lib|the_build_makes_the_writable_disk"
    "agentrun-linux-agent|--lib|in_a_mount_namespace"
    "agentrun-linux-agent|--lib|in_a_cgroup_of_its_own"
    "agentrun-linux-agent|--lib|as_another_user"
    "agentrun-capability|--lib|probe"
    "agentrun-daemon|--lib|on_a_hub_of_its_own"
    "agentrun-daemon|--test children|"
    "agentrun-daemon|--test pings|"
    "agentrun-daemon|--test datagrams|"
    "agentrun-daemon|--test connections|"
    "agentrun-daemon|--test remote_reads|"
)

# unlisted_skips <suite> <list> < <log>: the skips of the log that no line of the list names.
unlisted_skips() {
    awk -F '\t' -v suite="$1" '
        FNR == NR { if ($0 !~ /^#/ && NF >= 2 && $1 == suite) known[$2] = 1; next }
        /skipped:/ { for (text in known) if (index($0, text)) next; print }
    ' "$2" -
}

suite_bound="${AGENTRUN_SUITE_BOUND_SECS:-900}"

# what_hangs <session>: the processes of the session, the kernel stacks of their threads and the
# kernel's last messages.
what_hangs() {
    local pid task
    ps -s "$1" -o pid,ppid,stat,wchan:32,etimes,args 2>/dev/null | cut -c1-240 || true
    for pid in $(ps -s "$1" -o pid= 2>/dev/null || true); do
        for task in /proc/"$pid"/task/*; do
            echo "--- ${task#/proc/} $(cat "$task/comm" 2>/dev/null || true)"
            sudo -n cat "$task/stack" 2>/dev/null | head -12 || true
        done
    done | head -200 || true
    echo "--- the kernel's last messages"
    sudo -n dmesg 2>/dev/null | tail -40 || true
}

# bounded <log> <command>...: runs the command in a session of its own, its output in the log and here as
# it comes; 124 where it had not ended at the bound. Its output is a file and no pipe, so a process that
# survives its kill holds nobody who waits for the pipe's end.
bounded() {
    local log="$1" started="$SECONDS" session status=0
    shift
    setsid "$@" > "$log" 2>&1 < /dev/null &
    session=$!
    tail -n +1 -f --pid="$session" "$log" &
    while kill -0 "$session" 2>/dev/null; do
        if ((SECONDS - started >= suite_bound)); then
            echo "==> not ended after $suite_bound s:"
            what_hangs "$session"
            sudo -n pkill -KILL -s "$session" || true
            return 124
        fi
        sleep 0.2
    done
    wait "$session" || status=$?
    # The rest of the log is shown before the next suite's first line.
    wait "$!" || true
    return "$status"
}

results=()
failures=0
# hung <suite>: ends the run at a suite that did not end.
hung() {
    echo
    printf '%s\n' ${results[@]+"${results[@]}"}
    fail "$1 had not ended after $suite_bound s; the suites after it did not run"
}

for suite in "${suites[@]}"; do
    IFS='|' read -r package target filter <<<"$suite"
    read -r -a selection <<<"$target"
    echo "==> $package $target $filter"
    log="$(mktemp)"
    status=0
    # shellcheck disable=SC2086
    bounded "$log" cargo test --locked --config "$runner" -p "$package" "${selection[@]}" -- \
        $filter --nocapture --test-threads=1 || status=$?
    [ "$status" -ne 124 ] || hung "$suite"
    passed="$(sed -n 's/^test result: ok\. \([0-9]*\) passed.*/\1/p' "$log" | awk '{s += $1} END {print s + 0}')"
    skips="$(grep -c 'skipped:' "$log" || true)"
    unlisted="$(unlisted_skips "$suite" scripts/runner-skips.tsv < "$log")"
    rm -f "$log"
    if [ "$status" -ne 0 ]; then
        results+=("FAIL $suite")
        failures=$((failures + 1))
    elif [ "$passed" -eq 0 ]; then
        results+=("FAIL $suite: no test ran")
        failures=$((failures + 1))
    elif [ "$skips" -gt 0 ] && [ "$allow_skips" -eq 0 ]; then
        results+=("FAIL $suite: $skips skipped ($passed passed)")
        failures=$((failures + 1))
    elif [ -n "$unlisted" ]; then
        results+=("FAIL $suite: a skip that scripts/runner-skips.tsv does not list: $(printf '%s' "$unlisted" | head -1)")
        failures=$((failures + 1))
    else
        results+=("ok   $suite: $passed passed, $skips skipped")
    fi
done

# The engine's, the chains' and the block layer's own tests again on the filesystems a node's
# data directories may be: ext4, XFS with reflinks and btrfs, each a loop mount made here, the
# tests run as the calling user with their scratch files there.
filesystems=0
for fs in ext4 xfs btrfs; do
    filesystems=$((filesystems + 1))
    label="filesystem $fs: agentrun-cow, agentrun-chains, agentrun-block-sys"
    case "$fs" in
        ext4) mkfs=(mkfs.ext4 -q -F) ;;
        xfs) mkfs=(mkfs.xfs -q -m reflink=1) ;;
        btrfs) mkfs=(mkfs.btrfs -q) ;;
    esac
    if ! command -v "${mkfs[0]}" >/dev/null 2>&1; then
        if [ "$allow_skips" -eq 1 ]; then
            results+=("ok   $label: skipped, ${mkfs[0]} is not installed")
        else
            results+=("FAIL $label: ${mkfs[0]} is not installed")
            failures=$((failures + 1))
        fi
        continue
    fi
    echo "==> $label"
    scratch="$(mktemp -d)"
    status=0
    {
        truncate -s 1G "$scratch/image" &&
            "${mkfs[@]}" "$scratch/image" &&
            mkdir "$scratch/mnt" &&
            sudo -n mount -o loop "$scratch/image" "$scratch/mnt" &&
            sudo -n chmod 1777 "$scratch/mnt" &&
            bounded "$scratch/log" env TMPDIR="$scratch/mnt" cargo test --locked -p agentrun-cow \
                -p agentrun-chains -p agentrun-block-sys
    } || status=$?
    sudo -n umount "$scratch/mnt" 2>/dev/null || true
    rm -rf "$scratch"
    if [ "$status" -ne 0 ]; then
        results+=("FAIL $label")
        failures=$((failures + 1))
    else
        results+=("ok   $label")
    fi
done

echo
printf '%s\n' "${results[@]}"
total=$((${#suites[@]} + filesystems))
[ "$failures" -eq 0 ] || fail "$failures of $total suites failed"
echo "privileged-tests: $total suites passed"
