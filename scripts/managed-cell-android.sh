# The Android section of the cell drill: scripts/managed-cell-acceptance.sh sources this file, whose
# helpers and whose cell it uses. Node 0 runs Linux guests and node 1 Android guests.
#
#   placement  each template's guests run on the node of their system, and a Linux guest never lands
#              on the Android node, not even while no other node takes it
#   Android    its boot is complete, a tap is injected and a screenshot is taken through the data plane
#   refusals   what an Android guest does not support is refused by name and changes nothing
#   snapshot   its startup snapshot is built, and a create is served from it
#   pauses     by an expiry and by a request that names no retention: both rest on the node, though the
#              tenant archives at once
# shellcheck shell=bash

# How often a boot is tried while the cell learns of a template or of a drain, 2 s apart.
AC_TRIES=30
ac_size='"vcpus":2,"mem_mib":4096'

# A command line of Android's shell, in Android's namespaces.
android_sh() { # <id> <command line>
  local id="$1" line="$2" ticket k
  ticket="$(mint_connect "${id}")"
  [[ -n "${ticket}" ]] || { echo "no connect ticket for ${id}" >> "${report_dir}/guest.log"; return 97; }
  k="$(owner_index "${id}")"
  python3 scripts/agent-exec.py --sandbox "${id}" --ingress "127.0.0.1:$(node_ingress_port "${k:-1}")" \
    --ticket "${ticket}" --timeout "${MC_GUEST_TIMEOUT:-120}" -- \
    /run/agentrun-tools/bin/agentrun-agent --android-exec -- /system/bin/sh -c "${line}" \
    2>> "${report_dir}/guest.log" | tr -d '\r'
}

android_works() { # <id> <when>: Android is up, takes a tap and draws a screen
  local bytes
  acc_expect "Android reports its boot completed $2" 1 "$(android_sh "$1" 'getprop sys.boot_completed' | tail -n 1)"
  acc_expect "a tap is injected $2" ok "$(android_sh "$1" 'input tap 10 10 && echo ok' | tail -n 1)"
  bytes="$(android_sh "$1" 'screencap -p | wc -c' | tail -n 1 | tr -d ' ')"
  if [[ "${bytes}" =~ ^[0-9]+$ ]] && (( bytes > 1000 )); then
    acc_pass "a screenshot is taken $2 (${bytes} bytes)"
  else
    acc_fail "no screenshot $2: ${bytes:-nothing} bytes"
  fi
}

android_refused() { # <what> <status code> <words> <actual status>: a refusal by its code and its words
  status_is "$1 answers $2" "$2" "$4" || return
  if grep -qF -- "$3" "${last}"; then
    acc_pass "and says \"$3\""
  else
    acc_fail "$1 does not say \"$3\": $(head -c 300 "${last}")"
  fi
}

# android_boots <body> <node index> <what>: creates until one is served, as a cell that just learned of
# a template may refuse; the sandbox's ID in ANDROID_ID, empty where none was.
android_boots() {
  local body="$1" node="$2" what="$3" status="" try other=$(( 1 - $2 ))
  ANDROID_ID=""
  for (( try = 1; try <= AC_TRIES; try++ )); do
    status="$(create "${body}")"
    [[ "${status}" == 201 ]] && break
    sleep 2
  done
  status_is "${what} is served" 201 "${status}" || return 1
  ANDROID_ID="$(field sandbox_id)"
  acc_expect "${what} runs on ${node_ids[node]}" running "$(node_record_state "${node}" "${ANDROID_ID}")"
  acc_expect "and ${node_ids[other]} does not know it" 404 "$(node_record_state "${other}" "${ANDROID_ID}")"
}

# No Linux guest lands on the Android node while the Linux node is drained.
android_takes_no_linux() { # <boot body>
  local status="" id try landed=0
  status_is "the Linux node is drained" 200 "$(node_admin 0 POST /v1/drain '{}')" || return
  for (( try = 1; try <= AC_TRIES; try++ )); do
    status="$(create "$1")"
    [[ "${status}" == 201 ]] || break
    # The API server had not heard of the drain yet.
    id="$(field sandbox_id)"
    [[ "$(node_record_state 1 "${id}")" == 404 ]] || landed=$(( landed + 1 ))
    kill_sandbox "${id}" > /dev/null
    sleep 2
  done
  acc_expect "no Linux guest landed on the Android node" 0 "${landed}"
  if [[ "${status}" == 503 ]]; then
    acc_pass "a Linux boot is refused while only the Android node takes creates ($(field code))"
  else
    acc_fail "a Linux boot with only the Android node open: expected 503, got ${status}: $(head -c 300 "${last}")"
  fi
  status_is "the Linux node is undrained" 200 "$(node_admin 0 DELETE /v1/drain)"
}

# What the guest does not support is refused, and the guest goes on as it was.
android_refusals() { # <id> <registration file>
  local id="$1" registration="$2" body
  body="$(jpy "${registration}" '{**d, "start": {"argv": ["/system/bin/true"], "env": {}, "readiness": {"probe": {"kind": "exec", "argv": ["/system/bin/true"]}, "period_ms": 1000, "timeout_secs": 30}}}')"
  android_refused "an Android template with an application to start" 400 "does not support template startup" \
    "$(api PUT "/v1/templates/${tenant_id}/android-start" "${body}")"
  android_refused "a template of the running guest" 400 "does not support disk snapshots" \
    "$(api POST "/v1/sandboxes/${id}:template" "{\"name\":\"android-copy\",\"origin\":\"$(jv "${registration}" origin)\"}")"
  android_refused "an archived pause" 400 "pause it with retention node_local" "$(pause "${id}" '{"retention":"archived"}')"
  status_is "reading its environment answers 400" 400 "$(api GET "/v1/sandboxes/${id}/environment")"
  acc_expect "no refusal changed the sandbox" running "$(state_of "${id}")"
}

section_android() {
  acc_note "Android guests on ${node_ids[1]}, Linux guests on ${node_ids[0]}"
  local registration="${work}/android-registration.json" ref="${tenant_id}/android" status id op changed
  local linux_boot="{\"source\":{\"kind\":\"boot\",\"template\":\"${tenant_id}/linux\",\"vcpus\":1,\"mem_mib\":512}}"
  local android_boot="{\"source\":{\"kind\":\"boot\",\"template\":\"${ref}\",${ac_size}}}"
  local restore="\"source\":{\"kind\":\"restore\",\"from\":{\"kind\":\"startup\"},\"template\":\"${ref}\"}"

  # The Linux template, whose image the cell's own nodes declare as well.
  _acc_overlay_found "${mount_dir}/overlay-acceptance" || { acc_fail "the cell has no overlay root of its Linux image"; return; }
  register_pushed linux || return

  _acc_overlay_found "${mount_dir}/android-node" || { acc_fail "the Android image has no overlay root"; return; }
  acc_expect "the root's document names the Android runtime" android "$(acc_root_system)"
  "${bin}/agentrun-remote-image" publish --dir "${ACC_OVERLAY_OBJECTS}" --origin "${origin_toml}" \
    --manifest "$(jv "${ACC_OVERLAY_REPORT}" manifest_digest)" --backend firecracker \
    > "${registration}" 2>> "${report_dir}/remote-image.log" \
    || { acc_fail "agentrun-remote-image publish failed: $(tail -n 1 "${report_dir}/remote-image.log")"; return; }
  # The same manifest with a document that names another system.
  changed="$(jpy "${registration}" '{**d, "chain": d["chain"].replace("android", "linux")}')"
  android_refused "a registration whose document names Linux" 400 "its manifest names" \
    "$(api PUT "/v1/templates/${ref}" "${changed}")"
  status="$(api PUT "/v1/templates/${ref}" "$(cat "${registration}")")"
  status_is "the Android template is registered" 201 "${status}" || return
  acc_expect "its record names Android" android "$(field runtime.platform.os)"

  android_boots "${linux_boot}" 0 "a Linux boot" || return
  status_is "it is ended" 200 "$(kill_sandbox "${ANDROID_ID}")"
  android_boots "${android_boot}" 1 "an Android boot" || return
  id="${ANDROID_ID}"
  android_takes_no_linux "${linux_boot}"
  android_works "${id}" "after its boot"
  android_refusals "${id}" "${registration}"

  status="$(api POST "/v1/templates/${ref}/startup" "{${ac_size}}")"
  if status_is "the Android template's startup build is accepted" 202 "${status}"; then
    op="$(field operation_id)"
    acc_expect "the startup build succeeds" succeeded "$(operation_wait "${op}")"
    android_restores "${restore}"
  fi

  # The tenant archives at once, which an Android guest cannot do: its pause stays on the node.
  status_is "a pause that names no retention answers 200" 200 "$(pause "${id}")"
  acc_expect "the sandbox is paused" paused "$(state_of "${id}")"
  acc_expect "with its capture on the node" paused_local_ready "$(node_record_state 1 "${id}")"
  status_is "it is resumed" 200 "$(resume "${id}")"
  acc_expect "the sandbox runs" running "$(state_of "${id}")"
  android_works "${id}" "after its resume"
  status_is "it is ended" 200 "$(kill_sandbox "${id}")"
}

android_restores() { # <the source member of a restore of the startup snapshot>
  local status id
  status="$(create "{$1}")"
  if status_is "a create from the startup snapshot is served" 201 "${status}"; then
    id="$(field sandbox_id)"
    acc_expect "it is served from the snapshot" snapshot "$(field served_from)"
    acc_expect "on the Android node" running "$(node_record_state 1 "${id}")"
    android_works "${id}" "after its restore"
    status_is "it is ended" 200 "$(kill_sandbox "${id}")"
  fi
  status="$(create "{$1,\"lifecycle\":{\"ttl_secs\":5,\"on_expiry\":\"pause\"}}")"
  if status_is "a create that pauses when its time ends is served" 201 "${status}"; then
    id="$(field sandbox_id)"
    check "it is paused within 120 s" wait_state "${id}" paused 120
    acc_expect "with its capture on the node" paused_local_ready "$(node_record_state 1 "${id}")"
    status_is "it is ended" 200 "$(kill_sandbox "${id}")"
  fi
}
