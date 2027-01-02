#!/usr/bin/env bash
# The Cloud Hypervisor driver crate's privileged tests, against a real, published binary and the
# cloud-hypervisor recipe's kernel, on a scratch filesystem of the drill's own (`cloudhv-driver`).
#
# Two suites, each with every ignored test included and one test at a time: the spawn, binary
# and resize-proof integration tests, then the library's own. The crate's tests skip themselves
# where the host lacks what they need, printing `skipped:`, and cargo still exits 0: a suite
# therefore fails on any skip, and when nothing ran at all.
#
# The binding and flat-derivation cases need a real read-only block device; the drill makes one on
# its scratch (64 KiB of 0x5a, attached read-only) and detaches it before the unmount, failing the
# run if the detach fails. The tests name their namespaces and cgroup tree by their own process,
# so drills in other lanes share nothing with them. After the suites come the loads of guests on
# the VMM's vsock device, which need no node either. A guest on a TAP, adopted by a driver that
# replaces the one that started it and restored on a TAP of another namespace, needs a whole node:
# the acceptance scenario `further.32-guest-network-over-restarts` has it, on either VMM.
#
# Every step is a PASS or FAIL line of <report>/summary.txt and the last line is its RESULT.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 1
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh
# shellcheck source=scripts/acceptance-env.sh
source scripts/acceptance-env.sh

usage() {
  cat >&2 <<'EOF'
usage: scripts/cloudhv-driver-acceptance.sh --image FILE --mount DIR [options]

  --image FILE                scratch filesystem image to create; must not exist
  --mount DIR                 where it is mounted; absent or empty
  --cloud-hypervisor BINARY   Cloud Hypervisor as install-cloud-hypervisor-build.sh published it
                              from this tree ($AGENTRUN_CLOUD_HYPERVISOR)
  --kernel KERNEL             the cloud-hypervisor recipe's published kernel
                              ($AGENTRUN_CLOUD_HYPERVISOR_KERNEL)
  --busybox FILE              a static busybox whose `sleep` the spawn test runs in a VMM's place
                              ($AGENTRUN_BUSYBOX where it has one, else the host's busybox)
  --size SIZE                 scratch filesystem size (4G)
  --report-dir DIR            summary and logs (mktemp -d /tmp/cloudhv-driver-acceptance.XXXXXX)
EOF
  exit 2
}

# can_sleep <binary>: whether it is a `sleep` when run by that name, as the spawn test runs it.
can_sleep() { (exec -a sleep "$1" 0) > /dev/null 2>&1; }

# sleeping_busybox: the profile's busybox, or else the host's, whichever has a `sleep`. The
# profile's is the tools drive's, which may hold the applets the guest's init runs and no other.
sleeping_busybox() {
  local candidate
  for candidate in "${AGENTRUN_BUSYBOX:-}" "$(command -v busybox 2>/dev/null)"; do
    if [[ -n "${candidate}" ]] && can_sleep "${candidate}"; then
      printf '%s\n' "${candidate}"
      return 0
    fi
  done
  return 1
}

image=""
mount_dir=""
cloud_hv="${AGENTRUN_CLOUD_HYPERVISOR:-}"
kernel="${AGENTRUN_CLOUD_HYPERVISOR_KERNEL:-}"
busybox="$(sleeping_busybox)"
size="4G"
report_dir=""

while (( $# > 0 )); do
  case "$1" in
    --image) (( $# >= 2 )) || usage; image="$2"; shift 2 ;;
    --mount) (( $# >= 2 )) || usage; mount_dir="$2"; shift 2 ;;
    --cloud-hypervisor) (( $# >= 2 )) || usage; cloud_hv="$2"; shift 2 ;;
    --kernel) (( $# >= 2 )) || usage; kernel="$2"; shift 2 ;;
    --busybox) (( $# >= 2 )) || usage; busybox="$2"; shift 2 ;;
    --size) (( $# >= 2 )) || usage; size="$2"; shift 2 ;;
    --report-dir) (( $# >= 2 )) || usage; report_dir="$2"; shift 2 ;;
    *) usage ;;
  esac
done
for value in "${image}" "${mount_dir}" "${cloud_hv}" "${kernel}" "${busybox}"; do
  [[ -n "${value}" ]] || usage
done
mount_dir="$(realpath -m "${mount_dir}")"
acc_args_checked

[[ -n "${report_dir}" ]] || report_dir="$(mktemp -d /tmp/cloudhv-driver-acceptance.XXXXXX)"
acc_report_init "${report_dir}"

acc_require_host cargo losetup mount
acc_require_cloud_hypervisor "${cloud_hv}" "${kernel}" || acc_die "the Cloud Hypervisor and kernel pair is not this tree's"
cloud_hv="${ACC_CLOUD_HYPERVISOR:-$(readlink -f "${cloud_hv}")}"
kernel="${ACC_CLOUD_HYPERVISOR_KERNEL:-$(readlink -f "${kernel}")}"
acc_require_file "--busybox" "${busybox}"
can_sleep "${busybox}" || acc_die "--busybox ${busybox} has no sleep, which the spawn test runs in a VMM's place"

loop=""
teardown() {
  # The read-only device goes before the unmount, or the scratch stays busy.
  if [[ -n "${loop}" ]]; then
    if losetup -d "${loop}"; then
      acc_pass "the read-only block device ${loop} is detached"
    else
      acc_fail "the read-only block device ${loop} does not detach"
    fi
  fi
  acc_scratch_destroy "${cloud_hv}"
  acc_result "cloudhv-driver acceptance" "${report_dir}"
  exit $?
}

# A run that dies before it made the scratch has nothing to tear down.
acc_scratch_create "${image}" "${mount_dir}" "${size}" || acc_die "cannot make the scratch filesystem ${image} at ${mount_dir}"
trap teardown EXIT

# A test that needs a block device takes the first of /dev: this is one, read-only.
head -c 65536 /dev/zero | tr '\0' '\132' > "${mount_dir}/read-only.img" \
  || acc_die "cannot write the block device's image on the scratch"
loop="$(losetup --find --show --read-only "${mount_dir}/read-only.img")" \
  || acc_die "cannot attach ${mount_dir}/read-only.img read-only"
acc_pass "a read-only block device for the binding and flat-derivation cases (${loop})"

# run_suite <name> <cargo test selection...>: passes only when tests ran and none skipped itself.
run_suite() {
  local name="$1" log status=0 passed skipped
  shift
  log="${report_dir}/${name}.log"
  env TMPDIR="${mount_dir}" \
    AGENTRUN_CLOUD_HYPERVISOR_BINARY="$(readlink -f "${cloud_hv}")" \
    AGENTRUN_CLOUD_HYPERVISOR_KERNEL="$(readlink -f "${kernel}")" \
    AGENTRUN_TEST_STATIC_BINARY="${busybox}" \
    cargo test -p agentrun-vmm-cloud-hypervisor "$@" -- --include-ignored --test-threads 1 \
    > "${log}" 2>&1 || status=$?
  passed="$(sed -n 's/.*test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' "${log}" | awk '{ n += $1 } END { print n + 0 }')"
  skipped="$(grep -c 'skipped:' "${log}")"
  if (( status != 0 )); then
    acc_fail "${name}: cargo test failed (exit ${status}): $(grep -E '^test .* FAILED$|panicked' "${log}" | head -n 3 | tr '\n' ' ')"
  elif (( skipped > 0 )); then
    acc_fail "${name}: ${skipped} test(s) skipped themselves: $(grep 'skipped:' "${log}" | head -n 3 | tr '\n' ' ')"
  elif (( passed == 0 )); then
    acc_fail "${name}: no test ran"
  else
    acc_pass "${name}: ${passed} test(s) passed, none skipped"
  fi
}

run_suite integration --test spawn --test binary --test resize_proof
run_suite lib --lib

# The loads on the VMM's vsock device; the guest's program is linked statically.
guest_target="$(uname -m)-unknown-linux-musl"
built="$(realpath -m "${CARGO_TARGET_DIR:-${PWD}/target}")"
{ cargo build --locked -p agentrun-bench --bin agentrun-bench-vsock-device \
  && cargo build --locked --release -p agentrun-bench-guest --target "${guest_target}"; } \
  > "${report_dir}/vsock-device-build.log" 2>&1
acc_vsock_device cloud-hypervisor "${cloud_hv}" "${kernel}" "${built}/debug/agentrun-bench-vsock-device" \
  "${built}/${guest_target}/release/agentrun-bench-guest"
