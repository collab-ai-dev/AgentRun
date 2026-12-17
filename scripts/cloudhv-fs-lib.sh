#!/usr/bin/env bash
# The external vhost-user-fs steps of the Cloud Hypervisor drill, sourced by
# scripts/cloudhv-acceptance.sh when it is given --virtiofsd; never run on its own. It uses the
# drill's own helpers and variables (tenant, guest, chv_create, owner_file, sandbox_id, succeeds,
# bin, endpoint, secrets, report_dir, mount_dir, vms_dir, virtiofsd).
#
# The drill owns the reference provider: agentrund receives only its socket and never owns the
# provider process. A plain virtiofsd serves one connection, so its deployment must provide a
# fresh backend after a detach, and the node does not restart an external owner: that is why the
# backend is started twice, and why readiness waits for the socket's inode rather than connecting
# to it (a connection made as a probe would consume the backend's one connection).
#
# The mount is declared as a whole create request, because the command line names no mount.
#
# The steps carry the reference drill's names, so the two summaries line up step by step; the
# checks this drill adds keep names of their own, marked `fs:` (the owner manifest after the
# resume, the delete's 15 s bound, no VMM directory left by a refused create). A provider that does
# not come up stops the drill, as a missing precondition does.
#
# Steps:
#   - a cold boot with the socket: the guest reads the provider's file and writes one the
#     provider sees;
#   - a guest process holds the mount and a pause is asked: the pause is refused with `busy`, and
#     the filesystem stays usable;
#   - the holder is killed and the pause asked again: an idle filesystem detaches before its VM is
#     captured;
#   - a fresh backend, the host's file rewritten, then a resume: the VM restores and mounts
#     through it, external content does not roll back with the VM, and the guest's earlier write
#     is still in the provider;
#   - the provider is killed and the sandbox deleted while a read is submitted to it: an exec
#     outside the failed mount stays responsive, the delete finishes within 15 s, the run
#     directory and the VMM are gone, and the provider-owned socket inode and data survive;
#   - a create naming an absent socket is refused and leaves no VMM directory;
#   - a create naming a socket with no listener is refused at attach: a socket inode alone is no
#     proof of a vhost-user backend.
if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  echo "cloudhv-fs-lib.sh is sourced by scripts/cloudhv-acceptance.sh --virtiofsd, not run" >&2
  exit 2
fi
export LC_ALL=C

# Lists the guest processes that work under the shared mount, or kills them with -k.
FS_HOLDERS='for p in /proc/[0-9]*; do [ "$(readlink "$p/cwd" 2>/dev/null)" = /mnt/shared ] && echo "${p#/proc/}"; done; true'
FS_KILL_HOLDERS='for p in /proc/[0-9]*; do [ "$(readlink "$p/cwd" 2>/dev/null)" = /mnt/shared ] && kill -9 "${p#/proc/}"; done; true'

# fs_kernel_config <kernel>: the published configuration of the kernel's build: beside it, or
# beside the first kernel of the same recipe build.
fs_kernel_config() {
  local kernel="$1" recipe
  local -a found=()
  if [[ -f "${kernel}.config" ]]; then
    printf '%s\n' "${kernel}.config"
    return 0
  fi
  recipe="$(basename "${kernel}" | sed -n 's/.*-recipe-sha256-\([0-9a-f]\{64\}\)-binary-sha256-.*/\1/p')"
  [[ -n "${recipe}" ]] || return 1
  found=("$(dirname "${kernel}")"/*-recipe-sha256-"${recipe}"-binary-sha256-*.config)
  (( ${#found[@]} == 1 )) && [[ -f "${found[0]}" ]] || return 1
  printf '%s\n' "${found[0]}"
}

# fs_check_kernel <kernel>: the guest kernel carries the virtio-fs driver and ACPI PCI hotplug,
# as its published configuration says.
fs_check_kernel() {
  local config option
  config="$(fs_kernel_config "$1")" || acc_die "--virtiofsd: no published .config of $1 to check"
  for option in CONFIG_VIRTIO_FS=y CONFIG_HOTPLUG_PCI_ACPI=y; do
    grep -qxF "${option}" "${config}" || acc_die "--virtiofsd: the guest kernel lacks ${option} (${config})"
  done
}

# fs_backend_start: a fresh provider on the socket; ready once the socket's inode exists.
fs_backend_start() {
  local i
  if [[ -f "${fs_dir}/backend.pid" ]] && kill -0 "$(cat "${fs_dir}/backend.pid")" 2>/dev/null; then
    acc_stop fs-backend
  fi
  rm -f "${fs_sock}" "${fs_dir}/backend.pid"
  acc_start fs-backend "${report_dir}/fs-backend.log" \
    bash -c 'echo $$ > "$1"; shift; exec "$@"' fs-backend "${fs_dir}/backend.pid" \
    "${virtiofsd}" --socket-path "${fs_sock}" --shared-dir "${fs_shared}" --cache never \
    --sandbox none --socket-group agentrun-vmm
  for (( i = 0; i < 100; i++ )); do
    [[ -S "${fs_sock}" && -s "${fs_dir}/backend.pid" ]] && return 0
    sleep 0.1
  done
  return 1
}

# fs_request <file> <socket>: a boot of the acceptance template with the shared mount.
fs_request() {
  cat > "$1" <<EOF
{"source": {"kind": "boot", "template": "acceptance", "vcpus": 2, "mem_mib": 512},
 "delivery": {"warm": "never"},
 "mounts": [{"name": "shared", "guest_path": "/mnt/shared", "snapshot_policy": "excluded",
             "source": {"kind": "external_socket", "socket_path": "$2",
                        "export_id": "acceptance-shared", "access": "shared_write"}}]}
EOF
}

# The entries of the VMMs' directory, on one line.
fs_vms_listing() {
  ls -A "${vms_dir}" 2>/dev/null | tr '\n' ' '
}

# fs_exec_bounded <secs> <sandbox> <command...>: an exec that may not outlast the bound.
fs_exec_bounded() {
  local secs="$1" id="$2"
  shift 2
  timeout "${secs}" "${bin}/agentrun" --endpoint "${endpoint}" --token-file "${secrets}/tenant-token" \
    sandbox exec "${id}" -- "$@" 2>> "${report_dir}/cli.log"
}

# fs_refused <label> <request> <listing before>: the create is refused and leaves no VMM directory.
fs_refused() {
  local label="$1" request="$2" before="$3" answer id listing i
  answer="$(tenant create --request "${request}" 2>&1)"
  printf '== create %s\n%s\n' "${label}" "${answer}" >> "${report_dir}/cli.log"
  id="$(sandbox_id <<< "${answer}")"
  if [[ -n "${id}" ]]; then
    acc_fail "${label}: the create was served (${id})"
    tenant delete "${id}" >> "${report_dir}/cli.log" 2>&1
  else
    acc_pass "${label}: the create is refused ($(tail -n 1 <<< "${answer}"))"
  fi
  for (( i = 0; i < 40; i++ )); do
    listing="$(fs_vms_listing)"
    [[ "${listing}" == "${before}" ]] && break
    sleep 0.25
  done
  acc_expect "fs: ${label}: no VMM directory is left" "${before:-none}" "${listing:-none}"
}

fs_drill() {
  local id content later answer status held i owner run_dir vmm_pid version started took gone before
  fs_dir="${mount_dir}/fs"
  fs_shared="${fs_dir}/shared"
  fs_sock="${fs_dir}/backend.sock"
  mkdir -p "${fs_shared}"
  acc_note "the external vhost-user-fs steps, with ${virtiofsd} as the provider"

  # A cold boot with the socket.
  content="provider-$(acc_uuid_v7)"
  printf '%s\n' "${content}" > "${fs_shared}/from-provider"
  fs_backend_start || acc_die "the provider's socket ${fs_sock} did not appear"
  fs_request "${fs_dir}/create.json" "${fs_sock}"
  chv_create "a cold boot with the socket" --request "${fs_dir}/create.json" || return 1
  id="${chv_id}"
  acc_expect "the guest reads the provider's file" "${content}" "$(guest "${id}" cat /mnt/shared/from-provider)"
  succeeds "the guest writes a file" guest "${id}" sh -c "echo guest-${id} > /mnt/shared/from-guest && sync"
  acc_expect "the provider sees the guest's file" "guest-${id}" "$(cat "${fs_shared}/from-guest" 2>/dev/null)"

  # A guest process holds the mount, and a pause is asked.
  acc_start fs-holder "${report_dir}/fs-holder.log" "${bin}/agentrun" --endpoint "${endpoint}" \
    --token-file "${secrets}/tenant-token" sandbox exec "${id}" -- sh -c 'cd /mnt/shared && exec sleep 120'
  held=0
  for (( i = 0; i < 40; i++ )); do
    if [[ -n "$(guest "${id}" sh -c "${FS_HOLDERS}")" ]]; then
      held=1
      break
    fi
    sleep 0.25
  done
  if (( held )); then
    acc_pass "a guest process holds the mount"
  else
    acc_fail "no guest process came to hold the mount"
  fi
  status=0
  answer="$(tenant pause "${id}" 2>&1)" || status=$?
  printf '== pause with the mount held\n%s\n' "${answer}" >> "${report_dir}/cli.log"
  if (( status == 0 )); then
    acc_fail "a pause with the mount held was not refused"
    tenant resume "${id}" >> "${report_dir}/cli.log" 2>&1
  elif grep -qi busy <<< "${answer}"; then
    acc_pass "the pause is refused while a guest process holds the mount (busy)"
  else
    acc_fail "the pause was refused, but not as busy: $(tail -n 1 <<< "${answer}")"
  fi
  acc_expect "the filesystem stays usable after the refused pause" "${content}" \
    "$(guest "${id}" cat /mnt/shared/from-provider)"

  # The holder is killed and the pause asked again.
  guest "${id}" sh -c "${FS_KILL_HOLDERS}" > /dev/null
  acc_stop fs-holder
  succeeds "an idle filesystem detaches before its VM is captured (the pause is taken)" tenant pause "${id}"

  # A fresh backend, the host's file rewritten, then a resume.
  later="provider-later-$(acc_uuid_v7)"
  printf '%s\n' "${later}" > "${fs_shared}/from-provider"
  fs_backend_start || acc_die "the fresh provider's socket did not appear"
  succeeds "the VM restores and mounts through a fresh provider" tenant resume "${id}"
  acc_expect "external content does not roll back with the VM" "${later}" \
    "$(guest "${id}" cat /mnt/shared/from-provider)"
  acc_expect "the guest's earlier write is still in the provider" "guest-${id}" \
    "$(guest "${id}" cat /mnt/shared/from-guest)"

  # The provider is killed, and the sandbox deleted while a read is submitted to it.
  owner="$(owner_file "${id}")" || owner=""
  vmm_pid="" run_dir=""
  if [[ -n "${owner}" ]]; then
    vmm_pid="$(acc_json "${owner}" pid)"
    run_dir="$(dirname "${owner}")"
  else
    acc_fail "fs: no owner manifest names ${id} after the resume"
  fi
  if [[ -s "${fs_dir}/backend.pid" ]]; then
    kill -KILL "$(cat "${fs_dir}/backend.pid")" 2>/dev/null
  fi
  acc_start fs-reader "${report_dir}/fs-reader.log" "${bin}/agentrun" --endpoint "${endpoint}" \
    --token-file "${secrets}/tenant-token" sandbox exec "${id}" -- cat /mnt/shared/from-provider
  sleep 1
  version="$(fs_exec_bounded 15 "${id}" cat /proc/version)"
  if [[ "${version}" == Linux* ]]; then
    acc_pass "an exec outside the failed mount stays responsive"
  else
    acc_fail "an exec outside the failed mount did not answer within 15 s"
  fi
  started="$(acc_now_ms)"
  status=0
  timeout 60 "${bin}/agentrun" --endpoint "${endpoint}" --token-file "${secrets}/tenant-token" \
    sandbox delete "${id}" >> "${report_dir}/cli.log" 2>&1 || status=$?
  took=$(( $(acc_now_ms) - started ))
  if (( status == 0 && took <= 15000 )); then
    acc_pass "fs: the delete finishes within 15 s (${took} ms)"
  else
    acc_fail "fs: the delete took ${took} ms (exit ${status}), not 15 s at most"
  fi
  gone=0
  for (( i = 0; i < 40; i++ )); do
    if [[ -z "${run_dir}" || ! -e "${run_dir}" ]] && { [[ -z "${vmm_pid}" ]] || ! kill -0 "${vmm_pid}" 2>/dev/null; }; then
      gone=1
      break
    fi
    sleep 0.25
  done
  if (( gone )); then
    acc_pass "the run directory and the VMM are gone"
  else
    acc_fail "the run directory ${run_dir} or the VMM ${vmm_pid} is left"
  fi
  if [[ -S "${fs_sock}" ]]; then
    acc_pass "the provider-owned socket inode survives"
  else
    acc_fail "the provider-owned socket ${fs_sock} is gone"
  fi
  acc_expect "the provider's data survives" "guest-${id}" "$(cat "${fs_shared}/from-guest" 2>/dev/null)"
  acc_stop fs-reader

  # A create naming an absent socket.
  before="$(fs_vms_listing)"
  rm -f "${fs_dir}/absent.sock"
  fs_request "${fs_dir}/absent.json" "${fs_dir}/absent.sock"
  fs_refused "a create naming an absent socket" "${fs_dir}/absent.json" "${before}"

  # A create naming a socket with no listener: an inode alone is no proof of a backend.
  before="$(fs_vms_listing)"
  rm -f "${fs_dir}/silent.sock"
  python3 -I -c 'import socket, sys; socket.socket(socket.AF_UNIX).bind(sys.argv[1])' "${fs_dir}/silent.sock" \
    || acc_die "cannot make a socket inode with no listener"
  fs_request "${fs_dir}/silent.json" "${fs_dir}/silent.sock"
  fs_refused "a create naming a socket with no listener is refused at attach" "${fs_dir}/silent.json" "${before}"
}
