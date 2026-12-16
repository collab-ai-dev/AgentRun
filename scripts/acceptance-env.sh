#!/usr/bin/env bash
# The variables and defaults every drill derives from: where the binaries and the kit are, the
# ports a drill starts from, the tenant, and the guest network profile. Sourced by
# scripts/acceptance-lib.sh and by each drill; it only assigns values a caller has not set, so an
# exported value or a machine profile (.env, see .env.example) always wins.
#
# Sourcing makes no directory, starts no process and changes nothing on the host.

export LC_ALL=C

ACC_ENV_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
: "${ACC_TREE:=$(cd "${ACC_ENV_DIR}/.." && pwd)}"

# A machine profile, where one is named or the tree holds one: `KEY=value` lines as
# scripts/agentrun-env.sh checks them. Values already exported are kept.
_acc_env_profile() {
  local file="$1" line key value
  [[ -f "${file}" ]] || return 0
  while IFS= read -r line || [[ -n "${line}" ]]; do
    [[ "${line}" =~ ^[[:space:]]*(#|$) ]] && continue
    [[ "${line}" =~ ^[[:space:]]*(export[[:space:]]+)?([A-Z][A-Z0-9_]*)=(.*)$ ]] || continue
    key="${BASH_REMATCH[2]}"
    value="${BASH_REMATCH[3]}"
    [[ -n "${!key+set}" ]] && continue
    # A value written with `printf %q` reads back through eval of its quoting only.
    if [[ "${value}" =~ ^[\'\"$] ]]; then
      eval "value=${value}"
    fi
    printf -v "${key}" '%s' "${value}"
    export "${key?}"
  done < "${file}"
}
_acc_env_profile "${AGENTRUN_ENV_FILE:-${ACC_TREE}/.env}"
unset -f _acc_env_profile

# ----------------------------------------------------------------------------------------------
# The binaries this tree builds.

: "${AGENTRUN_PROFILE:=release}"
: "${AGENTRUN_TARGET_DIR:=${CARGO_TARGET_DIR:-${ACC_TREE}/target}}"
: "${AGENTRUN_BIN:=${AGENTRUN_TARGET_DIR}/${AGENTRUN_PROFILE}}"
: "${AGENTRUN_AGENTRUND:=${AGENTRUN_BIN}/agentrund}"
: "${AGENTRUN_CLI:=${AGENTRUN_BIN}/agentrun}"
: "${AGENTRUN_API_SERVER:=${AGENTRUN_BIN}/agentrun-api-server}"
: "${AGENTRUN_ADMIN:=${AGENTRUN_BIN}/agentrun-admin}"
: "${AGENTRUN_STORE:=${AGENTRUN_BIN}/agentrun-store}"
: "${AGENTRUN_INGRESS:=${AGENTRUN_BIN}/agentrun-ingress}"
: "${AGENTRUN_COLLECTOR:=${AGENTRUN_BIN}/agentrun-collector}"
: "${AGENTRUN_REMOTE_IMAGE:=${AGENTRUN_BIN}/agentrun-remote-image}"
: "${AGENTRUN_OCI_TEMPLATE:=${AGENTRUN_BIN}/agentrun-oci-template}"
: "${AGENTRUN_BENCH:=${AGENTRUN_BIN}/agentrun-bench}"
: "${AGENTRUN_BENCH_GUEST:=${AGENTRUN_BIN}/agentrun-bench-guest}"
: "${AGENTRUN_BENCH_ORIGIN:=${AGENTRUN_BIN}/agentrun-bench-origin-restore}"
: "${AGENTRUN_ACCEPTANCE_BIN:=${AGENTRUN_BIN}}"

# ----------------------------------------------------------------------------------------------
# The kit: the VMM and kernel pair, the tools drive and the root image. A runtime profile
# (scripts/prepare-agentrun-runtime.sh) names an immutable pair; acc_require_agentrun_runtime
# checks it against this tree before a drill uses it.

: "${AGENTRUN_KIT:=/opt/agentrun}"
: "${AGENTRUN_FIRECRACKER:=${AGENTRUN_KIT}/bin/firecracker}"
: "${AGENTRUN_KERNEL:=${AGENTRUN_KIT}/kernels/vmlinux}"
: "${AGENTRUN_CLOUD_HYPERVISOR:=${AGENTRUN_KIT}/bin/cloud-hypervisor}"
: "${AGENTRUN_CLOUD_HYPERVISOR_KERNEL:=${AGENTRUN_KIT}/kernels/vmlinux-cloud-hv}"
: "${AGENTRUN_TOOLS:=${AGENTRUN_KIT}/tools.img}"
: "${AGENTRUN_ROOTFS:=${AGENTRUN_KIT}/rootfs.ext4}"
: "${AGENTRUN_BUSYBOX:=$(command -v busybox 2>/dev/null || echo "${AGENTRUN_KIT}/bin/busybox")}"
: "${AGENTRUN_RUNTIME_DIR:=${AGENTRUN_KIT}/runtime}"

# ----------------------------------------------------------------------------------------------
# A node already running on the host, for the drills that measure one rather than start their own.

: "${AGENTRUN_ENDPOINT:=http://127.0.0.1:2670}"
: "${AGENTRUN_CONFIG:=/etc/agentrun/agentrund.toml}"
: "${AGENTRUN_DATA_DIR:=/var/lib/agentrun}"
: "${AGENTRUN_ARTIFACT_ROOT:=${AGENTRUN_DATA_DIR}/origin}"
: "${AGENTRUN_ADMIN_TOKEN_FILE:=/etc/agentrun/admin.token}"
: "${AGENTRUN_CONTROL_TOKEN_FILE:=/etc/agentrun/control.token}"
: "${AGENTRUN_TENANT_TOKEN_FILE:=/etc/agentrun/tenant.token}"
: "${AGENTRUN_TEMPLATE:=acceptance}"

# ----------------------------------------------------------------------------------------------
# The run: the tenant every drill's sandboxes belong to, where a run writes, the reachability a
# guest is checked against.

: "${AGENTRUN_TENANT:=accept01}"
: "${ACC_OVERLAY_TENANT:=${AGENTRUN_TENANT}}"
: "${AGENTRUN_REPORTS:=${ACC_TREE}/target/acceptance-reports}"
: "${AGENTRUN_SCRATCH:=/var/tmp/agentrun-acceptance}"
: "${AGENTRUN_PROBE_V4:=1.1.1.1}"
: "${AGENTRUN_PROBE_V6:=2606:4700:4700::1111}"
: "${AGENTRUN_DNS_RESOLVER:=1.1.1.1}"
: "${AGENTRUN_ALLOWED_NAME:=example.com}"

# The guest network profile a drill runs: the deployment's default, dual-stack, unless
# AGENTRUN_NATIVE_PROFILE names another (acc_native_profile reads it).
: "${AGENTRUN_NATIVE_PROFILE:=dual-stack}"

# Drills run on a shared host. Only a run that holds it alone may decide against a stored
# baseline, and only such a run removes nothing it did not make (it never does).
: "${AGENTRUN_EXCLUSIVE_HOST:=0}"

export AGENTRUN_PROFILE AGENTRUN_TARGET_DIR AGENTRUN_BIN AGENTRUN_AGENTRUND AGENTRUN_CLI \
  AGENTRUN_API_SERVER AGENTRUN_ADMIN AGENTRUN_STORE AGENTRUN_INGRESS AGENTRUN_COLLECTOR \
  AGENTRUN_REMOTE_IMAGE AGENTRUN_OCI_TEMPLATE AGENTRUN_BENCH AGENTRUN_BENCH_GUEST AGENTRUN_BENCH_ORIGIN \
  AGENTRUN_ACCEPTANCE_BIN AGENTRUN_KIT AGENTRUN_FIRECRACKER AGENTRUN_KERNEL \
  AGENTRUN_CLOUD_HYPERVISOR AGENTRUN_CLOUD_HYPERVISOR_KERNEL AGENTRUN_TOOLS AGENTRUN_ROOTFS \
  AGENTRUN_BUSYBOX AGENTRUN_RUNTIME_DIR AGENTRUN_ENDPOINT AGENTRUN_CONFIG AGENTRUN_DATA_DIR \
  AGENTRUN_ARTIFACT_ROOT AGENTRUN_ADMIN_TOKEN_FILE AGENTRUN_CONTROL_TOKEN_FILE \
  AGENTRUN_TENANT_TOKEN_FILE AGENTRUN_TEMPLATE AGENTRUN_TENANT ACC_OVERLAY_TENANT \
  AGENTRUN_REPORTS AGENTRUN_SCRATCH AGENTRUN_PROBE_V4 AGENTRUN_PROBE_V6 AGENTRUN_DNS_RESOLVER \
  AGENTRUN_ALLOWED_NAME AGENTRUN_NATIVE_PROFILE AGENTRUN_EXCLUSIVE_HOST
