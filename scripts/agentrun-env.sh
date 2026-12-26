#!/usr/bin/env bash
# The machine profile: the `KEY=value` file (default .env at the tree's root, or
# AGENTRUN_ENV_FILE) that names a lab host's kit, node and bearer files, and the remote host a
# local checkout prepares. scripts/acceptance-env.sh reads it; this checks it.
#
#   scripts/agentrun-env.sh check            every key is known and every file it names exists here
#   scripts/agentrun-env.sh check --remote   the keys a remote preparation needs are set; the files
#                                            are the remote host's, so none is looked for here
#   scripts/agentrun-env.sh show             the profile's values, the bearer files' contents never
#
# Exit 0 when the profile checks, 1 when it does not, 2 on a usage error.
set -uo pipefail
export LC_ALL=C

here="$(cd "$(dirname "$0")" && pwd)"
tree="$(cd "${here}/.." && pwd)"
file="${AGENTRUN_ENV_FILE:-${tree}/.env}"

usage() { echo "usage: $0 check [--remote] | show" >&2; exit 2; }

# The keys a profile may hold: the runtime pair, the kit, the node, and the remote preparation.
files=(AGENTRUN_FIRECRACKER AGENTRUN_KERNEL AGENTRUN_TOOLS AGENTRUN_ROOTFS AGENTRUN_BUSYBOX
  AGENTRUN_CONFIG AGENTRUN_ADMIN_TOKEN_FILE AGENTRUN_CONTROL_TOKEN_FILE AGENTRUN_TENANT_TOKEN_FILE
  AGENTRUN_CLOUD_HYPERVISOR AGENTRUN_CLOUD_HYPERVISOR_KERNEL)
dirs=(AGENTRUN_SCRATCH AGENTRUN_DATA_DIR AGENTRUN_ARTIFACT_ROOT AGENTRUN_KIT AGENTRUN_RUNTIME_DIR)
digests=(AGENTRUN_FIRECRACKER_SHA256 AGENTRUN_FIRECRACKER_SOURCE_SHA256 AGENTRUN_KERNEL_SHA256
  AGENTRUN_KERNEL_RECIPE_SHA256 AGENTRUN_CLOUD_HYPERVISOR_KERNEL_SHA256
  AGENTRUN_CLOUD_HYPERVISOR_KERNEL_RECIPE_SHA256)
values=(AGENTRUN_KERNEL_VERSION AGENTRUN_KERNEL_RELEASE AGENTRUN_KERNEL_SOURCE_TAG
  AGENTRUN_KERNEL_SOURCE_COMMIT AGENTRUN_PROBE_V4 AGENTRUN_PROBE_V6 AGENTRUN_DNS_RESOLVER
  AGENTRUN_ENDPOINT AGENTRUN_TEMPLATE AGENTRUN_TENANT AGENTRUN_NATIVE_PROFILE AGENTRUN_PROFILE
  AGENTRUN_EXCLUSIVE_HOST AGENTRUN_ALLOWED_NAME AGENTRUN_REPORTS)
remote=(AGENTRUN_REMOTE_HOST AGENTRUN_REMOTE_CHECKOUT AGENTRUN_REMOTE_SSH_OPTIONS
  AGENTRUN_REMOTE_VMM_DIR AGENTRUN_REMOTE_KERNEL_DIR AGENTRUN_REMOTE_RUNTIME_DIR
  AGENTRUN_REMOTE_KERNEL_SOURCE AGENTRUN_REMOTE_NODE_CONFIG)
remote_required=(AGENTRUN_REMOTE_HOST AGENTRUN_REMOTE_CHECKOUT)

declare -A known=()
for key in "${files[@]}" "${dirs[@]}" "${digests[@]}" "${values[@]}" "${remote[@]}"; do
  known["${key}"]=1
done

declare -A profile=()
declare -a order=()
problems=0
problem() { echo "${file}: $*" >&2; problems=$(( problems + 1 )); }

read_profile() {
  [[ -f "${file}" ]] || { echo "${file}: no such profile (copy .env.example)" >&2; exit 1; }
  local line number=0 key value
  while IFS= read -r line || [[ -n "${line}" ]]; do
    number=$(( number + 1 ))
    [[ "${line}" =~ ^[[:space:]]*(#|$) ]] && continue
    if [[ ! "${line}" =~ ^[[:space:]]*(export[[:space:]]+)?([A-Z][A-Z0-9_]*)=(.*)$ ]]; then
      problem "line ${number} is no KEY=value"
      continue
    fi
    key="${BASH_REMATCH[2]}"
    value="${BASH_REMATCH[3]}"
    if [[ "${value}" =~ ^[\'\"$] ]]; then
      eval "value=${value}" 2> /dev/null || { problem "line ${number}: ${key}'s value does not read back"; continue; }
    elif [[ "${value}" == *\\* ]]; then
      # The bare word of `printf %q`: \[2001:db8::1\]:443.
      # shellcheck disable=SC2162  # taking the backslashes is the point
      IFS= read value <<< "${value}"
    fi
    [[ -n "${known[${key}]:-}" ]] || problem "line ${number}: ${key} is no key of a profile"
    [[ -z "${profile[${key}]+set}" ]] || problem "line ${number}: ${key} is set twice"
    profile["${key}"]="${value}"
    order+=("${key}")
  done < "${file}"
}

check_local() {
  local key value
  for key in "${files[@]}"; do
    value="${profile[${key}]:-}"
    [[ -z "${value}" || -f "${value}" ]] || problem "${key} names ${value}, which is no file"
  done
  for key in "${dirs[@]}"; do
    value="${profile[${key}]:-}"
    [[ -z "${value}" || -d "${value}" ]] || problem "${key} names ${value}, which is no directory"
  done
  for key in "${digests[@]}"; do
    value="${profile[${key}]:-}"
    [[ -z "${value}" || "${value}" =~ ^[0-9a-f]{64}$ ]] || problem "${key} is no sha256: ${value}"
  done
  for key in AGENTRUN_FIRECRACKER AGENTRUN_KERNEL AGENTRUN_CLOUD_HYPERVISOR_KERNEL; do
    value="${profile[${key}]:-}"
    local want="${profile[${key}_SHA256]:-}"
    if [[ -n "${value}" && -f "${value}" && -n "${want}" ]]; then
      [[ "$(sha256sum "${value}" | cut -d' ' -f1)" == "${want}" ]] \
        || problem "${key} ${value} does not hash to ${key}_SHA256"
    fi
  done
  for key in AGENTRUN_ADMIN_TOKEN_FILE AGENTRUN_CONTROL_TOKEN_FILE AGENTRUN_TENANT_TOKEN_FILE; do
    value="${profile[${key}]:-}"
    [[ -z "${value}" || ! -f "${value}" ]] && continue
    local mode
    mode="$(stat -c %a "${value}" 2> /dev/null || stat -f %Lp "${value}")"
    [[ "${mode}" =~ ^[0-7]?[0-7]00$ ]] || problem "${key} ${value} is readable by others (mode ${mode})"
  done
  value="${profile[AGENTRUN_NATIVE_PROFILE]:-}"
  [[ -z "${value}" || "${value}" =~ ^(dual-stack|ipv4|ipv6)$ ]] \
    || problem "AGENTRUN_NATIVE_PROFILE ${value} is none of dual-stack, ipv4, ipv6"
}

check_remote() {
  local key
  for key in "${remote_required[@]}"; do
    [[ -n "${profile[${key}]:-}" ]] || problem "${key} is not set: a remote preparation needs it"
  done
  key="${profile[AGENTRUN_REMOTE_CHECKOUT]:-}"
  [[ -z "${key}" || "${key}" == /* ]] || problem "AGENTRUN_REMOTE_CHECKOUT ${key} is no absolute path"
}

command="${1:-}"
case "${command}" in
  check)
    shift
    mode=local
    case "${1:-}" in
      "") ;;
      --remote) mode=remote; shift ;;
      *) usage ;;
    esac
    (( $# == 0 )) || usage
    read_profile
    if [[ "${mode}" == remote ]]; then check_remote; else check_local; fi
    if (( problems > 0 )); then
      echo "${file}: ${problems} problem(s)" >&2
      exit 1
    fi
    echo "${file}: checks (${mode}, ${#order[@]} keys)"
    ;;
  show)
    (( $# == 1 )) || usage
    read_profile
    for key in "${order[@]}"; do
      printf '%s=%q\n' "${key}" "${profile[${key}]}"
    done
    (( problems == 0 )) || exit 1
    ;;
  *) usage ;;
esac
