#!/usr/bin/env bash
# The application templates: business images over the All-in-One image, built into templates
# that share one layer. Sourced (after scripts/acceptance-lib.sh) by the cold cell's --aio runs
# and by scripts/lab/kit-app-templates.sh; it sets no shell options of its own.
#
#   aio_business_images <aio-layout> <out-layout> <count> <data-mib> <description> [option...]
#       one image per business into a new OCI layout beside the AIO image; the options are
#       aio-business-images.py's --env and --files
#   aio_files_digest <dir>
#       the digest of the names and contents of the files of a --files directory
#   aio_make_templates <bin> <layout> <description> <count> <size> <cache-root>
#       produces and encodes every business into one directory of objects; sets AIO_TEMPLATES
#   aio_settle_table <secs>
#       the node file's [template.startup_settle], on stdout
#   aio_settle_failures <log>
#       how many settle commands a node's log says failed, ran past their bound or never ran
#   aio_template_tables <templates> <objects> <backend> <ready-secs> <dev-shm-mib>
#       the node file's [template.artifacts.biz-<i>] tables, on stdout
#   aio_template_starts <templates> <ready-secs> <dev-shm-mib> <out-dir>
#       each template's start as the wire's registration takes it, <out-dir>/biz-<i>.json
#   aio_publish_templates <bin> <templates> <origin-config> <backend> <out-dir> [starts-dir]
#       uploads each template's objects to a durable origin; <out-dir>/biz-<i>.json is the
#       registration body
#
# The encoder writes the objects for ACC_OVERLAY_TENANT (default accept01). Every function
# answers non-zero, with its reason on stderr, rather than ending the script that sourced it.

# The tables and reports are written in the C locale, as every script that sources this does.
export LC_ALL=C

AIO_GATEWAY_PORT=8080
AIO_BUSINESS_PORT=9900
AIO_SUPERVISOR_SOCKET="unix:///var/run/supervisor.sock"
AIO_SCRIPTS="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

aio_log() {
  printf 'aio: %s\n' "$*" >&2
}

# aio_files_digest <dir>: a kit's key holds it, not the path, so a changed file is another kit.
aio_files_digest() {
  (
    set -o pipefail
    cd "$1" || exit 1
    shopt -s nullglob
    files=(*)
    ((${#files[@]})) || { aio_log "$1 holds no file"; exit 1; }
    sha256sum -- "${files[@]}" | sha256sum | cut -d' ' -f1
  )
}

# aio_business_images <aio-layout> <out-layout> <count> <data-mib> <description> [option...]
aio_business_images() {
  local source="$1" out="$2" count="$3" data_mib="$4" description="$5"
  shift 5
  if [[ ! -f "${source}/index.json" ]]; then
    aio_log "${source} is not an OCI layout"
    return 1
  fi
  rm -rf "${out}"
  if ! python3 -I "${AIO_SCRIPTS}/aio-business-images.py" --layout "${source}" --out "${out}" \
      --count "${count}" --data-mib "${data_mib}" --description "${description}" "$@" > /dev/null; then
    aio_log "the business images of ${source} were not written"
    rm -rf "${out}"
    return 1
  fi
}

# aio_make_templates <bin> <layout> <description> <count> <size> <cache-root>
#
# Each business is produced over the AIO image as its base, so its template is two layers under
# an image of metadata: the AIO image's tree, and the business's own layer. Every template is
# encoded into one directory of objects, and the first layer of each must be the first's: a host
# keeps a layer by its disk chain (the chain document an encode names), not by its manifest.
# Each encode names the layer's artifact anew, so two templates' manifests of one layer differ
# while their chains are the same; a chain that differs is a layer every template would hold
# again, which is refused.
#
# The cache is keyed by the business description, the size, the count and the tenant the objects
# are written for, and is taken whole or not at all: a build is staged beside its name, made
# read-only and renamed. A template that fails any check of its build leaves nothing kept.
aio_make_templates() {
  local bin="$1" layout="$2" description="$3" count="$4" size="$5" root="$6"
  local tenant="${ACC_OVERLAY_TENANT:-accept01}"
  local key
  key=$({ cat "${description}"; printf 'size=%s count=%s tenant=%s\n' "${size}" "${count}" "${tenant}"; } \
    | sha256sum | cut -c1-16) || return 1
  AIO_TEMPLATES="${root}/${key}"
  if [[ -f "${AIO_TEMPLATES}/templates.tsv" ]]; then
    aio_log "templates ${key}: taken whole from ${AIO_TEMPLATES}"
    return 0
  fi
  if [[ -e "${AIO_TEMPLATES}" ]]; then
    aio_log "${AIO_TEMPLATES} exists but was not made whole; remove it"
    return 1
  fi
  local stage="${root}/.${key}.staging.$$"
  rm -rf "${stage}"
  mkdir -p "${stage}/objects" "${stage}/reports" "${stage}/work" || return 1
  cp "${description}" "${stage}/reports/businesses.json" || return 1
  printf 'name\tproduce_ms\tencode_ms\n' > "${stage}/reports/timings.tsv"
  local i name out produce encode started produced first_document="" document manifest vsize
  local layer_args metadata upper layers file
  for ((i = 0; i < count; i++)); do
    name="biz-${i}"
    out="${stage}/work/${name}"
    produce="${stage}/reports/${name}.produce.json"
    encode="${stage}/reports/${name}.encode.json"
    started=$(acc_now_ms)
    # agentrun-oci-template makes EROFS layers only and takes no --filesystem.
    if ! "${bin}/agentrun-oci-template" --layout "${layout}" --reference "${name}" --base aio \
        --size "${size}" --output "${out}" > "${produce}" 2> "${stage}/reports/${name}.produce.log"; then
      aio_log "${name}: the producer failed: $(tail -n 2 "${stage}/reports/${name}.produce.log" | tr '\n' ' ')"
      rm -rf "${stage}"
      return 1
    fi
    produced=$(acc_now_ms)
    layers=$(jq -r '.layers | length' "${produce}")
    metadata=$(jq -r '.metadata.file // empty' "${produce}")
    upper=$(jq -r '.upper.file // empty' "${produce}")
    if [[ "${layers}" != 2 || -z "${metadata}" || -z "${upper}" ]]; then
      aio_log "${name}: ${layers} layers, metadata '${metadata:-none}', upper '${upper:-none}': not two layers under an image of metadata"
      rm -rf "${stage}"
      return 1
    fi
    layer_args=()
    while IFS= read -r file; do
      layer_args+=(--layer "${out}/${file}")
    done < <(jq -r '.layers[].file' "${produce}")
    if ! "${bin}/agentrun-remote-image" encode-overlay "${layer_args[@]}" --metadata "${out}/${metadata}" \
        --upper "${out}/${upper}" --out "${stage}/objects" --tenant "${tenant}" \
        > "${encode}" 2> "${stage}/reports/${name}.encode.log"; then
      aio_log "${name}: the encoder failed: $(tail -n 2 "${stage}/reports/${name}.encode.log" | tr '\n' ' ')"
      rm -rf "${stage}"
      return 1
    fi
    printf '%s\t%s\t%s\n' "${name}" "$((produced - started))" "$(($(acc_now_ms) - produced))" \
      >> "${stage}/reports/timings.tsv"
    document=$(jq -r '[.images[] | select(.role == "overlay_lower")][0].document // empty' "${encode}")
    manifest=$(jq -r '.manifest_digest // empty' "${encode}")
    vsize=$(jq -r '[.images[] | select(.role == "overlay_upper")][0].virtual_size // empty' "${encode}")
    if [[ -z "${document}" || -z "${manifest}" || -z "${vsize}" ]]; then
      aio_log "${name}: the encode report names no first layer, manifest or upper"
      rm -rf "${stage}"
      return 1
    fi
    if (( i == 0 )); then
      first_document="${document}"
    elif [[ "${document}" != "${first_document}" ]]; then
      aio_log "${name}'s first layer is not biz-0's: its chain document is ${document}, not ${first_document}"
      rm -rf "${stage}"
      return 1
    fi
    printf '%s\t%s\t%s\t%s\t%s\n' "${name}" "${i}" "${manifest}" "${vsize}" "${document}" >> "${stage}/templates.tsv.partial"
    rm -rf "${out}"
  done
  rm -rf "${stage}/work"
  mv "${stage}/templates.tsv.partial" "${stage}/templates.tsv" || return 1
  chmod -R a-w "${stage}" || return 1
  if ! mv -T "${stage}" "${AIO_TEMPLATES}"; then
    chmod -R u+w "${stage}"
    rm -rf "${stage}"
    aio_log "${AIO_TEMPLATES} was made by another run meanwhile"
    [[ -f "${AIO_TEMPLATES}/templates.tsv" ]]
    return
  fi
  aio_log "templates ${key}: ${count} over one shared layer in ${AIO_TEMPLATES}"
}

# aio_settle_table <secs>
#
# The gateway answers before the image's other services have started; a snapshot taken while one
# of them still starts holds it starting, and every guest restored from it runs the rest of that
# start again. supervisord counts a program running once it has lived a second, before its start
# has done its work, so a program that still starts shows only as the guest's CPU. Hence three
# commands, each within 120 s: a listing, a wait until supervisord shows a RUNNING program and none
# STARTING or BACKOFF (failing on FATAL, EXITED or UNKNOWN), and a wait until the guest's vCPUs are
# at most 10 % busy over a 2 s reading; then the settle's wait.
aio_settle_table() {
  local secs="$1"
  python3 -I - "${secs}" "${AIO_SUPERVISOR_SOCKET}" <<'PY'
import json
import sys

secs = int(sys.argv[1])
socket = sys.argv[2]
supervisor = (
    "end=$(($(date +%s) + 120)); "
    "while :; do "
    f"out=$(supervisorctl -s {socket} status 2>&1); "
    "states=$(printf '%s\\n' \"$out\" | awk '{print $2}'); "
    "if printf '%s\\n' \"$states\" | grep -Eq '^(FATAL|EXITED|UNKNOWN)$'; then printf '%s\\n' \"$out\" >&2; exit 1; fi; "
    "if printf '%s\\n' \"$states\" | grep -q '^RUNNING$' && ! printf '%s\\n' \"$states\" | grep -Eq '^(STARTING|BACKOFF)$'; then exit 0; fi; "
    "if [ \"$(date +%s)\" -ge \"$end\" ]; then printf '%s\\n' \"$out\" >&2; exit 1; fi; "
    "sleep 1; "
    "done"
)
cpu = (
    "end=$(($(date +%s) + 120)); "
    "read_cpu() { set -- $(head -n 1 /proc/stat); shift; "
    "total=$(($1 + $2 + $3 + $4 + $5 + $6 + $7 + ${8:-0})); idle=$(($4 + $5)); }; "
    "while :; do "
    "read_cpu; t1=$total; i1=$idle; sleep 2; read_cpu; "
    "dt=$((total - t1)); di=$((idle - i1)); busy=100; "
    "if [ \"$dt\" -gt 0 ]; then busy=$((100 * (dt - di) / dt)); fi; "
    "if [ \"$busy\" -le 10 ]; then exit 0; fi; "
    "if [ \"$(date +%s)\" -ge \"$end\" ]; then echo \"the vCPUs stayed $busy % busy\" >&2; exit 1; fi; "
    "done"
)
commands = [["ls", "-al", "/"], ["sh", "-c", supervisor], ["sh", "-c", cpu]]
# A JSON string is a TOML basic string.
print("[template.startup_settle]")
print("commands = [")
for command in commands:
    print("  [" + ", ".join(json.dumps(word) for word in command) + "],")
print("]")
print("command_budget_ms = 150000")
print(f"wait_ms = {secs * 1000}")
PY
}

# aio_settle_failures <log>: settle commands the node's log names as failed, past their bound or
# never run.
aio_settle_failures() {
  local log="$1" count
  count=$(acc_log_plain "${log}" | grep -cE 'a settle command (failed|ran past its bound|did not run)' || true)
  printf '%s\n' "${count:-0}"
}

# aio_prime
#
# The prime of a template's start, as JSON: the first calls that an agent makes, which a startup
# build runs once the gateway answers, so that its checkpoint and its read record hold what they
# touch. A command in the shell service, one file written, read, listed and removed, and the
# business's own service. Each is a call of the image's gateway from inside the guest, with the
# image's own Python, and fails on any answer but 200; the service is given 60 s to come up, since
# the gateway answers before the image's other programs have started.
aio_prime() {
  python3 -I - "${AIO_GATEWAY_PORT}" "${AIO_BUSINESS_PORT}" <<'PY'
import json
import sys

gateway, business = (int(port) for port in sys.argv[1:3])
call = (
    "import json,sys,urllib.request as r; "
    f"q=r.Request('http://127.0.0.1:{gateway}'+sys.argv[1], sys.argv[2].encode(), "
    "{'Content-Type': 'application/json'}); "
    "a=r.urlopen(q, timeout=55); a.read(); sys.exit(a.status != 200)"
)
service = (
    "import sys,time,urllib.request as r\n"
    "end=time.monotonic()+60\n"
    "while True:\n"
    "  try:\n"
    f"    sys.exit(r.urlopen('http://127.0.0.1:{business}/', timeout=5).status != 200)\n"
    "  except OSError as e:\n"
    "    if time.monotonic() > end: sys.exit(str(e))\n"
    "    time.sleep(0.5)\n"
)
probe = "/tmp/agentrun-prime"
calls = [
    ("/v1/shell/exec", {"command": f"echo primed > {probe} && id -un", "timeout": 50}),
    ("/v1/file/read", {"file": probe}),
    ("/v1/file/list", {"path": "/tmp"}),
    ("/v1/shell/exec", {"command": f"rm -f {probe}", "timeout": 50}),
]
prime = [{"argv": ["python3", "-c", service], "timeout_ms": 70000}]
prime += [
    {"argv": ["python3", "-c", call, path, json.dumps(body)], "timeout_ms": 60000}
    for path, body in calls
]
print(json.dumps(prime))
PY
}

# aio_template_tables <templates> <objects> <backend> <ready-secs> <dev-shm-mib>
#
# Each template's table: its root's manifest, the image's own start with the /dev/shm and the
# prime, and a readiness check of the gateway. The start comes from the producer's report.
aio_template_tables() {
  local templates="$1" objects="$2" backend="$3" ready_secs="$4" dev_shm_mib="$5" prime
  prime=$(aio_prime) || return 1
  python3 -I - "${templates}" "${objects}" "${backend}" "${ready_secs}" "${dev_shm_mib}" "${AIO_GATEWAY_PORT}" "${prime}" <<'PY'
import json
import os
import sys

templates, objects, backend, ready, shm, port = sys.argv[1:7]
prime = json.loads(sys.argv[7])
q = json.dumps  # a JSON string is a TOML basic string
with open(os.path.join(templates, "templates.tsv")) as handle:
    rows = [line.rstrip("\n").split("\t") for line in handle if line.strip()]
for name, _ident, manifest, _vsize, _document in rows:
    with open(os.path.join(templates, "reports", f"{name}.produce.json")) as handle:
        start = json.load(handle)["start"]
    table = f"template.artifacts.{name}"
    print(f"[{table}]")
    print(f"backend = {q(backend)}")
    print("mounts = []")
    print()
    print(f"[{table}.remote_rootfs]")
    print(f"manifest_path = {q(os.path.join(objects, manifest))}")
    print()
    print(f"[{table}.start]")
    print("argv = [" + ", ".join(q(word) for word in start["argv"]) + "]")
    print("env = {" + ", ".join(f"{q(k)} = {q(v)}" for k, v in sorted(start["env"].items())) + "}")
    print(f"cwd = {q(start.get('cwd') or '/')}")
    print(f"user = {q(start.get('user') or 'root')}")
    print(f"dev_shm_mib = {int(shm)}")
    print("prime = [")
    for command in prime:
        words = ", ".join(q(word) for word in command["argv"])
        print(f"  {{ argv = [{words}], timeout_ms = {command['timeout_ms']} }},")
    print("]")
    print()
    print(f"[{table}.start.readiness]")
    print("period_ms = 500")
    print(f"timeout_secs = {int(ready)}")
    print(f'probe = {{ kind = "http", port = {int(port)}, path = "/v1/ping" }}')
    print()
PY
}

# aio_template_starts <templates> <ready-secs> <dev-shm-mib> <out-dir>
#
# The wire start of each template, as a registration carries it.
aio_template_starts() {
  local templates="$1" ready_secs="$2" dev_shm_mib="$3" out="$4" prime
  mkdir -p "${out}" || return 1
  prime=$(aio_prime) || return 1
  python3 -I - "${templates}" "${ready_secs}" "${dev_shm_mib}" "${out}" "${AIO_GATEWAY_PORT}" "${prime}" <<'PY'
import json
import os
import sys

templates, ready, shm, out, port = sys.argv[1:6]
prime = json.loads(sys.argv[6])
with open(os.path.join(templates, "templates.tsv")) as handle:
    rows = [line.rstrip("\n").split("\t") for line in handle if line.strip()]
for name, *_rest in rows:
    with open(os.path.join(templates, "reports", f"{name}.produce.json")) as handle:
        suggested = json.load(handle)["start"]
    start = {
        "argv": suggested["argv"],
        "env": suggested["env"],
        "cwd": suggested.get("cwd") or "/",
        "user": suggested.get("user") or "root",
        "dev_shm_mib": int(shm),
        "readiness": {
            "probe": {"kind": "http", "port": int(port), "path": "/v1/ping"},
            "period_ms": 500,
            "timeout_secs": int(ready),
        },
        "prime": prime,
    }
    with open(os.path.join(out, f"{name}.json.partial"), "w") as handle:
        json.dump(start, handle, sort_keys=True)
    os.rename(os.path.join(out, f"{name}.json.partial"), os.path.join(out, f"{name}.json"))
PY
}

# aio_publish_templates <bin> <templates> <origin-config> <backend> <out-dir> [starts-dir]
#
# Each template is published from a directory of hard links to the shared objects, so a
# publication reads its own directory while no object is stored twice.
aio_publish_templates() {
  local bin="$1" templates="$2" origin="$3" backend="$4" out="$5" starts="${6:-}"
  local name ident manifest vsize document dir body
  mkdir -p "${out}" || return 1
  while IFS=$'\t' read -r name ident manifest vsize document; do
    [[ -n "${name}" ]] || continue
    dir=$(mktemp -d "${out}/.publish-${name}.XXXXXX") || return 1
    if ! cp -al "${templates}/objects/." "${dir}/"; then
      rm -rf "${dir}"
      aio_log "${name}: its objects were not linked"
      return 1
    fi
    body="${out}/${name}.json"
    if ! "${bin}/agentrun-remote-image" publish --dir "${dir}" --origin "${origin}" \
        --manifest "${manifest}" --backend "${backend}" > "${body}.partial" 2> "${out}/${name}.publish.log"; then
      rm -rf "${dir}"
      aio_log "${name}: the publication failed: $(tail -n 2 "${out}/${name}.publish.log" | tr '\n' ' ')"
      return 1
    fi
    rm -rf "${dir}"
    if [[ -n "${starts}" && -f "${starts}/${name}.json" ]]; then
      jq --slurpfile start "${starts}/${name}.json" '. + {start: $start[0]}' "${body}.partial" > "${body}" \
        || return 1
      rm -f "${body}.partial"
    else
      mv "${body}.partial" "${body}" || return 1
    fi
    aio_log "${name}: published (${manifest}, ${vsize} bytes)"
  done < "${templates}/templates.tsv"
}
