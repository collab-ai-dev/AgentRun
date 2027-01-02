#!/usr/bin/env bash
# The drill library. Every acceptance drill sources this file; it sources acceptance-env.sh beside
# it for the variables and defaults. Sourcing defines functions and default values only: it makes
# no directory, starts no process and changes nothing on the host.
#
# Four rules run through every function here, and they are what make a drill safe to run on a
# host shared with other people's work:
#
# - Nothing is found by pattern on a command line, and nothing a run did not make is removed.
#   Every teardown works from records the run itself wrote: pid files and unit records under the
#   run directory, the names a node's configuration and log give, the egress group records on
#   the run's own scratch.
# - A node's own leftovers are its own. A node keeps its cgroup tree, its policy and claim tables,
#   its hub, its VMM namespace and its uplink when it stops, because its guests outlive it. They
#   are destroyed by the node's own names, read from its log or its configuration, never by a
#   glob.
# - A run proves it has what it needs rather than assuming it. The VMM and kernel pair is checked
#   against this tree's source and recipe digests, more strictly than the node's own start.
# - Several drills share a host through claimed native planes, never through politeness.
#
# Conventions: a function that checks something returns non-zero and says why on standard error;
# acc_die is kept for a precondition the run cannot go on without. acc_die exits the shell it runs
# in, so call it in the drill's own shell, not inside "$(...)".

export LC_ALL=C

ACC_LIB_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
: "${ACC_TREE:=$(cd "${ACC_LIB_DIR}/.." && pwd)}"
if [[ -f "${ACC_LIB_DIR}/acceptance-env.sh" ]]; then
  # shellcheck source=acceptance-env.sh
  source "${ACC_LIB_DIR}/acceptance-env.sh"
fi

# acc_pass, acc_fail, acc_skip, acc_unported and the RESULT line.
# shellcheck source=drill-verdict.sh
source "${ACC_LIB_DIR}/drill-verdict.sh"

# State of this run. Arrays are this shell's own; a nested drill claims or inherits by the
# exported values below.
: "${ACC_SUMMARY:=/dev/null}"
: "${ACC_OWN_NODE_IDS:=}"
: "${ACC_OWN_CONFIGS:=}"
# What acc_http adds to each call: a cell whose listeners take mutual TLS names the CA and an
# identity here.
ACC_CURL_ARGS=()
ACC_SLOT_FDS=()
ACC_CLAIM_FD=""
ACC_BOUNDS=()
ACC_SCRATCH_BINDS=()
ACC_EXITING=()
declare -gA ACC_REMOTE_BIN=()

# The host's native planes and the shape of each.
: "${ACC_PLANES:=10}"
: "${ACC_PLANE_UID_BASE:=64980}"
: "${ACC_SLOT_DIR:=/run/agentrun-acceptance}"
ACC_PLANE_MARK_MASK=$(( 0xfc000000 ))

# ----------------------------------------------------------------------------------------------
# Reporting and control flow

# acc_report_init <report-dir>: makes the directory and truncates its summary.txt, which every
# later line goes to as well as standard output.
acc_report_init() {
  local dir="${1:-}"
  [[ -n "${dir}" ]] || acc_die "acc_report_init needs a report directory"
  mkdir -p "${dir}" || acc_die "cannot make the report directory ${dir}"
  ACC_REPORT_DIR="$(cd "${dir}" && pwd)"
  ACC_SUMMARY="${ACC_REPORT_DIR}/summary.txt"
  : > "${ACC_SUMMARY}" || acc_die "cannot write ${ACC_SUMMARY}"
  ACC_RUN_STARTED_MS="$(acc_now_ms)"
  export ACC_REPORT_DIR
}

# acc_note <text>: a timestamped line to standard output and the summary.
acc_note() {
  local line
  printf -v line '%(%H:%M:%S)T %s' -1 "$*"
  printf '%s\n' "${line}"
  if [[ -n "${ACC_SUMMARY:-}" ]]; then
    printf '%s\n' "${line}" >> "${ACC_SUMMARY}" 2>/dev/null || true
  fi
}

# acc_die <text>: a precondition the run cannot continue without. Exits 1, which runs the
# drill's EXIT trap (its teardown) when one is installed.
acc_die() {
  ACC_FAILURES=$(( ${ACC_FAILURES:-0} + 1 ))
  acc_note "FAIL $*"
  if [[ "${ACC_SUMMARY:-/dev/null}" == /dev/null ]]; then
    printf '%s\n' "$*" >&2
  fi
  exit 1
}

# acc_expect <description> <expected> <actual>: the comparison every assertion goes through,
# string equality. A pass prints "<description> (<actual>)", a failure
# "<description>: expected E, got A".
acc_expect() {
  local description="$1" expected="$2" actual="${3:-}"
  if [[ "${actual}" == "${expected}" ]]; then
    acc_pass "${description} (${actual})" "${description}"
    return 0
  fi
  acc_fail "${description}: expected ${expected}, got ${actual}"
  return 1
}

# acc_vsock_device <firecracker|cloud-hypervisor> <binary> <kernel> <bench> <guest program>: the loads
# of guests on the VMM's vsock device, on a guest that the bench boots by hand.
acc_vsock_device() {
  local log="${ACC_REPORT_DIR}/vsock-device.log"
  if [[ ! -x "$4" || ! -x "$5" ]]; then
    acc_fail "the loads on the vsock device: $4, or $5 for the guest, is not built"
  elif "$4" --vmm "$1" --binary "$(readlink -f "$2")" --kernel "$(readlink -f "$3")" --guest-program "$5" \
    > "${ACC_REPORT_DIR}/vsock-device.json" 2> "${log}"; then
    acc_pass "the loads on the vsock device"
  else
    acc_fail "the loads on the vsock device: $(grep -m1 -E "WRONG|^agentrun-bench" "${log}" || tail -1 "${log}")"
  fi
}

# acc_now_ms: the wall clock in milliseconds, from bash's own clock. `date +%s%3N` is not portable:
# a coreutils such as uutils ignores the width of %3N.
acc_now_ms() {
  local now="${EPOCHREALTIME:-}"
  if [[ -z "${now}" ]]; then
    printf '%(%s)T000\n' -1
    return 0
  fi
  local seconds="${now%%[.,]*}" fraction="${now#*[.,]}000"
  printf '%d\n' "$(( seconds * 1000 + 10#${fraction:0:3} ))"
}

# acc_args_checked: a script calls this once it has checked its arguments' form and before it
# reads anything. With ACC_ARGS_ONLY=1 the run ends here, so a runner can check a drill's command
# line without touching the host.
acc_args_checked() {
  ACC_ARGS_CHECKED=1
  if [[ "${ACC_ARGS_ONLY:-0}" == 1 ]]; then
    printf 'arguments checked\n'
    exit 0
  fi
}

# acc_index_of <name> <names...>: the position of name among names, from zero; status 1 when
# absent.
acc_index_of() {
  local name="$1" index=0 item
  shift
  for item in "$@"; do
    if [[ "${item}" == "${name}" ]]; then
      printf '%d\n' "${index}"
      return 0
    fi
    index=$(( index + 1 ))
  done
  return 1
}

# acc_json <file|-> <key-or-index...>: one value of a JSON document by a path of keys (a number
# indexes a list), printed with Python's print, so booleans read True/False and null None; a list
# or an object prints as JSON. Status 1 when the path is absent.
acc_json() {
  python3 -I -c '
import json, sys
source = sys.argv[1]
document = json.load(sys.stdin if source == "-" else open(source, encoding="utf-8"))
node = document
for part in sys.argv[2:]:
    if isinstance(node, list):
        try:
            node = node[int(part)]
        except (ValueError, IndexError):
            sys.exit(1)
    elif isinstance(node, dict) and part in node:
        node = node[part]
    else:
        sys.exit(1)
print(json.dumps(node) if isinstance(node, (dict, list)) else node)
' "$@"
}

# ----------------------------------------------------------------------------------------------
# TOML, carefully: the node file is the shipped example edited key by key, never written whole.

# The editor every acc_toml_* function runs. It reads the file line by line (headers, keys and
# their values, multi-line arrays and strings included) and checks the result with tomllib.
_ACC_TOML_PY='
import json, os, re, sys
try:
    import tomllib
except ModuleNotFoundError:
    try:
        import tomli as tomllib
    except ModuleNotFoundError:
        tomllib = None

SQ = chr(39)
Q3D = "\"" * 3
Q3S = SQ * 3
SEG = re.compile(r"\s*(\"(?:[^\"\\]|\\.)*\"|" + SQ + "[^" + SQ + "]*" + SQ + r"|[A-Za-z0-9_-]+)\s*")
KEYPART = r"(?:\"(?:[^\"\\]|\\.)*\"|" + SQ + "[^" + SQ + "]*" + SQ + r"|[A-Za-z0-9_-]+)"
KEY = re.compile(r"^\s*(" + KEYPART + r"(?:\s*\.\s*" + KEYPART + r")*)\s*=")
TABLE = re.compile(r"^\s*\[\s*([^\[\]#]+?)\s*\]\s*(?:#.*)?$")
ARRAY = re.compile(r"^\s*\[\[\s*([^\[\]#]+?)\s*\]\]\s*(?:#.*)?$")


def fail(message, code=3):
    sys.stderr.write(message + "\n")
    sys.exit(code)


def split_path(text):
    text = text.strip()
    parts, pos = [], 0
    if not text:
        return parts
    while True:
        match = SEG.match(text, pos)
        if not match:
            raise ValueError("not a key: " + text)
        part = match.group(1)
        if part[0] == "\"":
            part = json.loads(part)
        elif part[0] == SQ:
            part = part[1:-1]
        parts.append(part)
        pos = match.end()
        if pos == len(text):
            return parts
        if text[pos] != ".":
            raise ValueError("not a key: " + text)
        pos += 1


def dotted(text):
    return ".".join(split_path(text))


def value_end(lines, first, start):
    depth, mode, no = 0, None, first
    while no < len(lines):
        text = lines[no]
        j = start if no == first else 0
        while j < len(text):
            c = text[j]
            if mode is None:
                if text.startswith(Q3D, j) or text.startswith(Q3S, j):
                    mode = text[j:j + 3]
                    j += 3
                    continue
                if c == "\"" or c == SQ:
                    mode = c
                elif c in "[{":
                    depth += 1
                elif c in "]}":
                    depth -= 1
                elif c == "#":
                    break
                j += 1
            elif mode in (Q3D, Q3S):
                if mode == Q3D and c == "\\":
                    j += 2
                    continue
                if text.startswith(mode, j):
                    mode = None
                    j += 3
                    continue
                j += 1
            else:
                if mode == "\"" and c == "\\":
                    j += 2
                    continue
                if c == mode:
                    mode = None
                j += 1
        if mode in ("\"", SQ):
            mode = None
        if mode is None and depth <= 0:
            return no
        no += 1
    return len(lines) - 1


def scan(lines):
    items, no = [], 0
    while no < len(lines):
        text = lines[no]
        bare = text.strip()
        if not bare or bare.startswith("#"):
            no += 1
            continue
        match = ARRAY.match(text)
        if match:
            items.append({"kind": "header", "array": True, "name": dotted(match.group(1)), "first": no, "last": no})
            no += 1
            continue
        match = TABLE.match(text)
        if match:
            items.append({"kind": "header", "array": False, "name": dotted(match.group(1)), "first": no, "last": no})
            no += 1
            continue
        match = KEY.match(text)
        if match:
            last = value_end(lines, no, match.end())
            items.append({"kind": "key", "name": dotted(match.group(1)), "first": no, "last": last})
            no = last + 1
            continue
        no += 1
    return items


def sections(items):
    out = [[None, []]]
    for item in items:
        if item["kind"] == "header":
            out.append([item, []])
        else:
            out[-1][1].append(item)
    return out


def read(path):
    try:
        with open(path, encoding="utf-8") as handle:
            return handle.read().split("\n")
    except OSError as error:
        fail(f"{path}: {error.strerror}")


def parse_text(text):
    if tomllib is None:
        return None
    return tomllib.loads(text)


def write(path, lines, before):
    text = "\n".join(lines)
    if tomllib is not None:
        try:
            tomllib.loads(text)
        except Exception as error:
            fail(f"{path}: the edit would leave a file that does not parse ({error}); it is left as it was")
    temp = f"{path}.acc-edit.{os.getpid()}"
    with open(temp, "w", encoding="utf-8") as handle:
        handle.write(text)
    try:
        os.chmod(temp, os.stat(path).st_mode & 0o7777)
    except OSError:
        pass
    os.replace(temp, path)


def load(path):
    if tomllib is None:
        fail("python3 has neither tomllib nor tomli: no TOML can be read")
    try:
        with open(path, "rb") as handle:
            return tomllib.load(handle)
    except OSError as error:
        fail(f"{path}: {error.strerror}")
    except Exception as error:
        fail(f"{path}: {error}")


MISSING = object()


def lookup(document, table, key):
    node = document
    for part in (split_path(table) if table else []) + split_path(key):
        if not isinstance(node, dict) or part not in node:
            return MISSING
        node = node[part]
    return node


def show(value):
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (dict, list)):
        return json.dumps(value, default=str)
    return str(value)


def cmd_get(path, table, key, *default):
    value = lookup(load(path), table, key)
    if value is MISSING:
        if default:
            print(default[0])
            return
        sys.exit(1)
    print(show(value))


def cmd_set(path, table, key, value):
    lines = read(path)
    before = list(lines)
    if tomllib is not None:
        try:
            tomllib.loads("v = " + value)
        except Exception as error:
            fail(f"{path}: the value {value!r} of {key} is not TOML ({error})")
    name = dotted(table) if table else ""
    keyname = dotted(key)
    found = []
    for header, body in sections(scan(lines)):
        if name == "" and header is None:
            found.append((header, body))
        elif header is not None and not header["array"] and header["name"] == name:
            found.append((header, body))
    if len(found) != 1:
        fail(f"{path}: the table [{table}] appears {len(found)} times; a key is set only in a table that appears exactly once", 4)
    header, body = found[0]
    line = f"{key} = {value}"
    same = [item for item in body if item["name"] == keyname]
    if same:
        lines[same[0]["first"]:same[0]["last"] + 1] = [line]
    elif body:
        lines.insert(body[-1]["last"] + 1, line)
    else:
        lines.insert(header["first"] + 1 if header else 0, line)
    write(path, lines, before)


def cmd_drop(path, table):
    lines = read(path)
    before = list(lines)
    name = dotted(table)
    dead = set()
    for header, body in sections(scan(lines)):
        if header is not None and (header["name"] == name or header["name"].startswith(name + ".")):
            last = body[-1]["last"] if body else header["first"]
            dead.update(range(header["first"], last + 1))
            continue
        if header is not None and header["array"]:
            continue
        prefix = "" if header is None else header["name"] + "."
        for item in body:
            full = prefix + item["name"]
            if full == name or full.startswith(name + "."):
                dead.update(range(item["first"], item["last"] + 1))
    if dead:
        write(path, [line for no, line in enumerate(lines) if no not in dead], before)


def cmd_valid(path):
    load(path)


def cmd_count(path, table):
    name = dotted(table)
    print(sum(1 for item in scan(read(path)) if item["kind"] == "header" and not item["array"] and item["name"] == name))


def cmd_prepend(path, text):
    lines = read(path)
    before = list(lines)
    headers = [item for item in scan(lines) if item["kind"] == "header"]
    at = headers[0]["first"] if headers else len(lines)
    while at > 0 and lines[at - 1].strip().startswith("#"):
        at -= 1
    lines[at:at] = text.rstrip("\n").split("\n") + [""]
    write(path, lines, before)


def cmd_append(path, text):
    lines = read(path)
    before = list(lines)
    while lines and lines[-1].strip() == "":
        lines.pop()
    lines += [""] + text.rstrip("\n").split("\n") + [""]
    write(path, lines, before)


def cmd_names(path):
    document = load(path)
    node = document.get("node", {})
    node_id = node.get("node_id", "")
    if not node_id:
        fail(f"{path}: [node] names no node_id")
    system_dir = node.get("system_dir", "/var/lib/agentrun")
    data_dirs = node.get("data_dirs") or [system_dir]
    print("\t".join([node_id, system_dir, data_dirs[0]]))
    print(node.get("run_dir", "/run/agentrun"))
    print("\t".join(data_dirs))


COMMANDS = {
    "get": cmd_get, "set": cmd_set, "drop": cmd_drop, "valid": cmd_valid, "count": cmd_count,
    "prepend": cmd_prepend, "append": cmd_append, "names": cmd_names,
}
try:
    COMMANDS[sys.argv[1]](*sys.argv[2:])
except ValueError as error:
    fail(str(error))
'

_acc_toml() {
  python3 -I -c "${_ACC_TOML_PY}" "$@"
}

# acc_toml_set <file> <table> <key> <value>: sets one key in place; the value is TOML as written
# ('"text"', 12, '[1, 2]'). The table must exist exactly once, so a file that drifted fails here by
# name instead of starting a node with a key it ignores. An empty table names the file's top.
acc_toml_set() {
  (( $# == 4 )) || acc_die "acc_toml_set needs <file> <table> <key> <value>, not: $*"
  local out
  if ! out="$(_acc_toml set "$1" "$2" "$3" "$4" 2>&1)"; then
    acc_die "acc_toml_set [$2] $3 in $1: ${out}"
  fi
}

# acc_toml_get <file> <table> <key> [default] (or --default <value> anywhere): one value, a string
# without its quotes, a boolean as true/false, a list or table as JSON. Without a default an
# absent key is status 1.
acc_toml_get() {
  local -a words=()
  local default="" have_default=0
  while (( $# > 0 )); do
    if [[ "$1" == --default ]]; then
      default="${2:-}"
      have_default=1
      shift 2 || shift
      continue
    fi
    words+=("$1")
    shift
  done
  if (( ${#words[@]} == 4 )); then
    default="${words[3]}"
    have_default=1
  fi
  (( ${#words[@]} >= 3 )) || { echo "acc_toml_get needs <file> <table> <key> [default]" >&2; return 2; }
  if (( have_default )); then
    _acc_toml get "${words[0]}" "${words[1]}" "${words[2]}" "${default}"
  else
    _acc_toml get "${words[0]}" "${words[1]}" "${words[2]}"
  fi
}

# acc_toml_drop <file> <table>: removes the table, every array-of-tables entry of that name and
# their sub-tables, and the same name written as a key of its parent (an inline table or array).
acc_toml_drop() {
  (( $# == 2 )) || acc_die "acc_toml_drop needs <file> <table>, not: $*"
  local out
  if ! out="$(_acc_toml drop "$1" "$2" 2>&1)"; then
    acc_die "acc_toml_drop [$2] in $1: ${out}"
  fi
}

# acc_toml_valid <file>: whether the file parses; the reason on standard error when not.
acc_toml_valid() {
  local out
  if ! out="$(_acc_toml valid "$1" 2>&1)"; then
    printf '%s is not valid TOML: %s\n' "$1" "${out}" >&2
    return 1
  fi
}

# ----------------------------------------------------------------------------------------------
# Requirements and the immutable runtime

# acc_require_host <command...>: Linux, root, bash 5 and each command present (with the
# library's own tools).
acc_require_host() {
  [[ "$(uname -s)" == Linux ]] || acc_die "this drill runs on Linux only"
  (( EUID == 0 )) || acc_die "this drill runs as root"
  (( BASH_VERSINFO[0] >= 5 )) || acc_die "bash 5 or newer is required: the library reads bash's own clock"
  local tool
  local -a missing=()
  for tool in python3 flock setpriv sha256sum findmnt timeout "$@"; do
    command -v "${tool}" >/dev/null 2>&1 || missing+=("${tool}")
  done
  (( ${#missing[@]} == 0 )) || acc_die "the host lacks: ${missing[*]}"
}

# acc_require_file <description> <path>: a readable regular file.
acc_require_file() {
  local description="$1" path="${2:-}"
  [[ -n "${path}" ]] || acc_die "${description} is required"
  [[ -f "${path}" && -r "${path}" ]] || acc_die "${description} ${path} is not a readable file"
}

_acc_sha256() {
  sha256sum "$1" | cut -d' ' -f1
}

# Whether a file has any write bit.
_acc_writable_bits() {
  local mode
  mode="$(stat -c %a "$1")" || return 0
  (( (8#${mode} & 8#222) != 0 ))
}

# A published artifact: a regular file, not a symlink, with no write bit.
_acc_immutable_file() {
  local flag="$1" path="$2"
  [[ -e "${path}" ]] || acc_die "${flag} ${path} does not exist"
  [[ ! -L "${path}" ]] || acc_die "${flag} ${path} is a symlink, not a published file"
  [[ -f "${path}" ]] || acc_die "${flag} ${path} is not a regular file"
  if _acc_writable_bits "${path}"; then
    acc_die "${flag} ${path} has a write bit: a published artifact is read-only"
  fi
}

# acc_vmm_name_digests <flag> <binary>: a VMM binary's name proves its build,
# <vmm>-v<version>-<arch>-source-sha256-<digest>-binary-sha256-<digest>; the bytes must hash to
# the binary digest. Sets ACC_VMM_KIND, ACC_VMM_VERSION, ACC_VMM_ARCH, ACC_VMM_SOURCE and
# ACC_VMM_BINARY_SHA256.
acc_vmm_name_digests() {
  local flag="$1" binary="$2" name
  name="$(basename "${binary}")"
  local pattern='^([a-z][a-z-]*[a-z])-v(.+)-(x86_64|aarch64)-source-sha256-([0-9a-f]{64})-binary-sha256-([0-9a-f]{64})$'
  [[ "${name}" =~ ${pattern} ]] \
    || acc_die "${flag} ${binary}: the name does not say its build (<vmm>-v<version>-<arch>-source-sha256-<digest>-binary-sha256-<digest>)"
  ACC_VMM_KIND="${BASH_REMATCH[1]}"
  ACC_VMM_VERSION="${BASH_REMATCH[2]}"
  ACC_VMM_ARCH="${BASH_REMATCH[3]}"
  ACC_VMM_SOURCE="${BASH_REMATCH[4]}"
  ACC_VMM_BINARY_SHA256="${BASH_REMATCH[5]}"
  local actual
  actual="$(_acc_sha256 "${binary}")" || acc_die "${flag} ${binary} cannot be read"
  [[ "${actual}" == "${ACC_VMM_BINARY_SHA256}" ]] \
    || acc_die "${flag} ${binary}: its bytes hash to ${actual}, not the ${ACC_VMM_BINARY_SHA256} its name says"
}

_acc_host_arch() {
  case "$(uname -m)" in
    x86_64 | amd64) echo x86_64 ;;
    aarch64 | arm64) echo aarch64 ;;
    *) uname -m ;;
  esac
}

# The current source digest an installer computes for this tree, into _ACC_DIGEST.
_acc_source_digest() {
  local installer="$1" digest
  [[ -x "${installer}" ]] || acc_die "${installer} is missing: this tree cannot say its VMM source digest"
  digest="$("${installer}" --source-digest 2>/dev/null | tail -n 1)"
  [[ "${digest}" =~ ^[0-9a-f]{64}$ ]] || acc_die "${installer} --source-digest gave no digest"
  _ACC_DIGEST="${digest}"
}

# _acc_require_kernel <flag> <kernel> <recipe> <release-line|any> <variable>: a published guest kernel of
# this tree's recipe: its name says its recipe and binary digests, its bytes match, it and its
# .config, .source-tag and .source-commit carry no write bit, its .config holds the EROFS options
# an overlay root needs, and the recipe digest this tree computes for its tag and commit is the
# one in its name. Sets the variable to the canonical path.
_acc_require_kernel() {
  local flag="$1" given="$2" recipe="$3" line="$4" variable="$5" kernel name
  [[ -n "${given}" ]] || acc_die "${flag} is required"
  kernel="$(readlink -f "${given}")" || acc_die "${flag} ${given} does not resolve"
  _acc_immutable_file "${flag}" "${kernel}"
  name="$(basename "${kernel}")"
  local pattern='^([A-Za-z][A-Za-z0-9_]*)-(.+)-(x86_64|aarch64)-recipe-sha256-([0-9a-f]{64})-binary-sha256-([0-9a-f]{64})$'
  [[ "${name}" =~ ${pattern} ]] \
    || acc_die "${flag} ${kernel}: the name does not say its build (<kernel>-<release>-<arch>-recipe-sha256-<digest>-binary-sha256-<digest>)"
  local release="${BASH_REMATCH[2]}" arch="${BASH_REMATCH[3]}" recipe_digest="${BASH_REMATCH[4]}" binary="${BASH_REMATCH[5]}"
  [[ "${arch}" == "$(_acc_host_arch)" ]] || acc_die "${flag} ${kernel} is built for ${arch}, not this host"
  [[ "$(_acc_sha256 "${kernel}")" == "${binary}" ]] || acc_die "${flag} ${kernel}: its bytes are not the build its name says"
  if [[ "${line}" != any && "${release}" != "${line}" && "${release}" != "${line}".* ]]; then
    acc_die "${flag} ${kernel} is a ${release} kernel, not ${line}"
  fi
  local side
  for side in config source-tag source-commit; do
    _acc_immutable_file "${flag} (its .${side})" "${kernel}.${side}"
  done
  local option
  for option in CONFIG_EROFS_FS=y CONFIG_EROFS_FS_XATTR=y CONFIG_EROFS_FS_POSIX_ACL=y \
    CONFIG_EROFS_FS_SECURITY=y CONFIG_EROFS_FS_ZIP=y CONFIG_EROFS_FS_ZIP_LZMA=y CONFIG_EROFS_FS_ZIP_DEFLATE=y; do
    grep -qxF "${option}" "${kernel}.config" || acc_die "${flag} ${kernel}: its .config lacks ${option}, which an overlay root needs"
  done
  local tag commit builder current pinned
  tag="$(< "${kernel}.source-tag")"
  commit="$(< "${kernel}.source-commit")"
  [[ "${commit}" =~ ^[0-9a-f]{40}$ ]] || acc_die "${flag} ${kernel}: its .source-commit is not a commit"
  builder="${ACC_TREE}/scripts/guest/build-kernel.sh"
  [[ -x "${builder}" ]] || acc_die "${builder} is missing: this tree cannot say its kernel recipe digest"
  pinned="$(sed -n 's/^AL_TAG=//p' "${builder}" | head -n 1)"
  local -a pins=()
  if [[ "${tag}" != "${pinned}" && "${recipe}" != pvm-* ]]; then
    pins=(--source-tag "${tag}" --source-commit "${commit}" --version "$(sed -E 's/^([0-9]+\.[0-9]+).*/\1/' <<< "${release}")")
  fi
  current="$("${builder}" --recipe "${recipe}" ${pins[@]+"${pins[@]}"} --recipe-digest 2>/dev/null | tail -n 1)"
  [[ "${current}" =~ ^[0-9a-f]{64}$ ]] || acc_die "scripts/guest/build-kernel.sh --recipe ${recipe} --recipe-digest gave no digest"
  [[ "${current}" == "${recipe_digest}" ]] \
    || acc_die "${flag} ${kernel} was built from recipe ${recipe_digest}, not this tree's ${current}: publish it with scripts/guest/build-kernel.sh"
  printf -v "${variable}" '%s' "${kernel}"
}

# acc_require_agentrun_runtime <firecracker> <kernel> [android]: verifies and canonicalises the
# Firecracker and kernel pair, more strictly than the node's own start: a published, read-only
# binary of this tree's source (by digest), a release of 1.17 or newer with the direct I/O patch,
# and a kernel of this tree's recipe. A drill that boots Android alone gives an empty <kernel>. Sets
# ACC_FIRECRACKER and ACC_KERNEL (and ACC_ANDROID_KERNEL), the canonical paths the drill then uses.
acc_require_agentrun_runtime() {
  local given="${1:-}" kernel="${2:-}" android="${3:-}" binary
  [[ "$(uname -s)" == Linux ]] || acc_die "the VMM runtime is Linux only"
  [[ -n "${given}" ]] || acc_die "--firecracker is required"
  binary="$(readlink -f "${given}")" || acc_die "--firecracker ${given} does not resolve"
  _acc_immutable_file --firecracker "${binary}"
  [[ -x "${binary}" ]] || acc_die "--firecracker ${binary} is not executable"
  acc_vmm_name_digests --firecracker "${binary}"
  [[ "${ACC_VMM_KIND}" == firecracker ]] || acc_die "--firecracker ${binary} is a ${ACC_VMM_KIND} build"
  [[ "${ACC_VMM_ARCH}" == "$(_acc_host_arch)" ]] || acc_die "--firecracker ${binary} is built for ${ACC_VMM_ARCH}"
  local current
  _acc_source_digest "${ACC_TREE}/scripts/install-firecracker-build.sh"
  current="${_ACC_DIGEST}"
  [[ "${ACC_VMM_SOURCE}" == "${current}" ]] \
    || acc_die "--firecracker ${binary} was built from source ${ACC_VMM_SOURCE}, not this tree's ${current}: publish it with scripts/install-firecracker-build.sh"
  local version help major minor
  version="$("${binary}" --version 2>&1 | head -n 1)"
  [[ "${version}" =~ v?([0-9]+)\.([0-9]+)\.([0-9]+)(-[0-9A-Za-z.]+)? ]] || acc_die "--firecracker ${binary} reports no version: ${version}"
  major="${BASH_REMATCH[1]}"
  minor="${BASH_REMATCH[2]}"
  [[ "${BASH_REMATCH[0]#v}" == "${ACC_VMM_VERSION}" ]] \
    || acc_die "--firecracker ${binary} reports ${BASH_REMATCH[0]}, not the ${ACC_VMM_VERSION} its name says"
  (( major > 1 || (major == 1 && minor >= 17) )) || acc_die "--firecracker ${binary} is ${ACC_VMM_VERSION}: AgentRun needs 1.17 or newer"
  help="$("${binary}" --help 2>&1)"
  [[ "${help}" == *--direct-io-block-devices* ]] \
    || acc_die "--firecracker ${binary} lacks --direct-io-block-devices: it is not AgentRun's build"
  ACC_FIRECRACKER="${binary}"
  # A PVM host starts the PVM recipe's kernel only, and a hardware host does not start it.
  if [[ -z "${kernel}" && -n "${android}" ]]; then
    :
  elif [[ -d /sys/module/kvm_pvm ]]; then
    _acc_require_kernel --kernel "${kernel}" pvm-x86_64 6.12 ACC_KERNEL
  else
    _acc_require_kernel --kernel "${kernel}" "firecracker-$(_acc_host_arch)" 6.18 ACC_KERNEL
  fi
  if [[ -n "${android}" ]]; then
    _acc_require_kernel --android-kernel "${android}" android-x86_64 6.18 ACC_ANDROID_KERNEL
    export ACC_ANDROID_KERNEL
  fi
  export ACC_FIRECRACKER ACC_KERNEL="${ACC_KERNEL:-}"
}

# acc_require_cloud_hypervisor <cloud-hypervisor> <kernel>: the same for Cloud Hypervisor, as
# install-cloud-hypervisor-build.sh publishes it from this tree's source: no symlink, the current
# source digest in its name, release line 55, the options the node's driver passes. Sets
# ACC_CLOUD_HYPERVISOR and ACC_CLOUD_HYPERVISOR_KERNEL (also as ACC_CLOUD_HV and
# ACC_CLOUD_HV_KERNEL).
acc_require_cloud_hypervisor() {
  local given="${1:-}" kernel="${2:-}" binary
  [[ "$(uname -s)" == Linux ]] || acc_die "the VMM runtime is Linux only"
  [[ -n "${given}" ]] || acc_die "--cloud-hypervisor is required"
  [[ ! -L "${given}" ]] || acc_die "--cloud-hypervisor ${given} is a symlink: name the published file"
  binary="$(realpath -e "${given}")" || acc_die "--cloud-hypervisor ${given} does not exist"
  _acc_immutable_file --cloud-hypervisor "${binary}"
  [[ -x "${binary}" ]] || acc_die "--cloud-hypervisor ${binary} is not executable"
  acc_vmm_name_digests --cloud-hypervisor "${binary}"
  [[ "${ACC_VMM_KIND}" == cloud-hypervisor ]] || acc_die "--cloud-hypervisor ${binary} is a ${ACC_VMM_KIND} build"
  local current
  _acc_source_digest "${ACC_TREE}/scripts/install-cloud-hypervisor-build.sh"
  current="${_ACC_DIGEST}"
  [[ "$(basename "${binary}")" == *"-source-sha256-${current}-"* ]] \
    || acc_die "--cloud-hypervisor ${binary} was built from source ${ACC_VMM_SOURCE}, not this tree's ${current}: publish it with scripts/install-cloud-hypervisor-build.sh"
  local version help option
  version="$("${binary}" --version 2>&1 | head -n 1)"
  [[ "${version}" =~ ^cloud-hypervisor\ v55\. ]] || acc_die "--cloud-hypervisor ${binary} reports ${version}: the node takes release line 55"
  help="$("${binary}" --help 2>&1)"
  for option in 'memory_restore_mode=copy|ondemand|copyonwrite' 'resume=true|false' --guest-reset-action exit-vmm; do
    [[ "${help}" == *"${option}"* ]] || acc_die "--cloud-hypervisor ${binary} lacks ${option}, which the node's driver passes"
  done
  ACC_CLOUD_HYPERVISOR="${binary}"
  _acc_require_kernel --cloud-hypervisor-kernel "${kernel}" "cloud-hypervisor-$(_acc_host_arch)" any ACC_CLOUD_HYPERVISOR_KERNEL
  ACC_CLOUD_HV="${ACC_CLOUD_HYPERVISOR}"
  ACC_CLOUD_HV_KERNEL="${ACC_CLOUD_HYPERVISOR_KERNEL}"
  export ACC_CLOUD_HYPERVISOR ACC_CLOUD_HYPERVISOR_KERNEL ACC_CLOUD_HV ACC_CLOUD_HV_KERNEL
}

# acc_require_agentrun_config <config>: proves a config for an already-running authoritative node
# names the exact immutable pair checked above.
acc_require_agentrun_config() {
  local config="$1" backend binary kernel
  acc_require_file "the node file" "${config}"
  backend="$(acc_toml_get "${config}" vmm backend firecracker)"
  case "${backend}" in
    firecracker)
      [[ -n "${ACC_FIRECRACKER:-}" ]] || acc_die "acc_require_agentrun_config runs after acc_require_agentrun_runtime"
      binary="$(acc_toml_get "${config}" vmm.firecracker binary "")"
      kernel="$(acc_toml_get "${config}" vmm.firecracker kernel "")"
      [[ "$(readlink -f "${binary}")" == "${ACC_FIRECRACKER}" ]] \
        || acc_die "${config} names Firecracker ${binary:-(none)}, not ${ACC_FIRECRACKER}"
      [[ "$(readlink -f "${kernel}")" == "${ACC_KERNEL}" ]] \
        || acc_die "${config} names kernel ${kernel:-(none)}, not ${ACC_KERNEL}"
      ;;
    cloud-hv)
      [[ -n "${ACC_CLOUD_HYPERVISOR:-}" ]] || acc_die "acc_require_agentrun_config runs after acc_require_cloud_hypervisor"
      binary="$(acc_toml_get "${config}" vmm.cloud_hv binary "")"
      kernel="$(acc_toml_get "${config}" vmm.cloud_hv kernel "")"
      [[ "$(readlink -f "${binary}")" == "${ACC_CLOUD_HYPERVISOR}" ]] \
        || acc_die "${config} names Cloud Hypervisor ${binary:-(none)}, not ${ACC_CLOUD_HYPERVISOR}"
      [[ "$(readlink -f "${kernel}")" == "${ACC_CLOUD_HYPERVISOR_KERNEL}" ]] \
        || acc_die "${config} names kernel ${kernel:-(none)}, not ${ACC_CLOUD_HYPERVISOR_KERNEL}"
      ;;
    *) acc_die "${config} names backend ${backend}, which no immutable pair covers" ;;
  esac
}

# The start of a process, in seconds since the epoch, from /proc.
_acc_proc_started() {
  local pid="$1" stat rest ticks boot hz
  stat="$(cat "/proc/${pid}/stat" 2>/dev/null)" || return 1
  rest="${stat##*) }"
  ticks="$(awk '{ print $20 }' <<< "${rest}")"
  boot="$(awk '$1 == "btime" { print $2 }' /proc/stat)"
  hz="$(getconf CLK_TCK)"
  printf '%d\n' "$(( boot + ticks / hz ))"
}

# The start of a process in clock ticks since boot: with its pid, what names it uniquely.
_acc_proc_ticks() {
  local stat
  stat="$(cat "/proc/$1/stat" 2>/dev/null)" || return 1
  awk '{ print $20 }' <<< "${stat##*) }"
}

_acc_proc_state() {
  local stat
  stat="$(cat "/proc/$1/stat" 2>/dev/null)" || return 1
  awk '{ print $1 }' <<< "${stat##*) }"
}

# The arguments of a process, one a line.
_acc_proc_args() {
  tr '\0' '\n' < "/proc/$1/cmdline" 2>/dev/null
}

# Every running agentrund control process as "<pid>\t<config>": found by its executable's name and
# the form of its arguments, never by a pattern over a command line.
_acc_control_processes() {
  local proc pid exe config
  local -a args
  for proc in /proc/[0-9]*; do
    pid="${proc#/proc/}"
    exe="$(readlink "${proc}/exe" 2>/dev/null)" || continue
    exe="${exe% (deleted)}"
    [[ "$(basename "${exe}")" == agentrund ]] || continue
    [[ "$(_acc_proc_state "${pid}")" != Z ]] || continue
    mapfile -t args < <(_acc_proc_args "${pid}")
    (( ${#args[@]} == 3 )) && [[ "${args[1]}" == --config ]] || continue
    config="${args[2]}"
    [[ "${config}" == /* ]] || config="$(readlink "${proc}/cwd" 2>/dev/null)/${config}"
    printf '%s\t%s\n' "${pid}" "$(realpath -m "${config}")"
  done
}

# acc_require_running_agentrun_config <config>: proves exactly one running agentrund was started
# from that config after its last update; reading the file alone is not enough.
acc_require_running_agentrun_config() {
  local config want changed pid started count=0 line
  config="$1"
  acc_require_file "the node file" "${config}"
  want="$(realpath -m "${config}")"
  changed="$(stat -c %Y "${config}")"
  while IFS=$'\t' read -r pid line; do
    [[ "${line}" == "${want}" ]] || continue
    count=$(( count + 1 ))
    started="$(_acc_proc_started "${pid}")" || continue
    (( started >= changed )) \
      || acc_die "agentrund ${pid} started before ${config} last changed: restart it so it reads the file as it is"
  done < <(_acc_control_processes)
  (( count == 1 )) || acc_die "${count} running agentrund control processes name ${config}; exactly one must"
}

# acc_require_socket_fit <mount>: the node binds a socket per guest under its system directory and
# a unix socket path holds 107 bytes, so it refuses to start with too long a directory; this
# checks it where the message is readable. The deepest path is
# <mount>/<ACC_DATA_TAIL>/vms/<30-byte id>/vsock.sock_<10 digits>; with ACC_PAGED=1 a memory
# backing's pager listener, nine bytes deeper.
acc_require_socket_fit() {
  local mount="${1%/}" base deepest what
  base="${mount}/${ACC_DATA_TAIL:-node}"
  deepest="${base}/vms/fc-0000000000000000-0000000000/vsock.sock_0000000000"
  what="a guest's vsock socket"
  if [[ "${ACC_PAGED:-0}" == 1 ]]; then
    deepest="${base}/memory-backings/$(printf '%038d' 0)/pager.sock"
    what="a memory backing's pager listener"
  fi
  if (( ${#deepest} > 107 )); then
    acc_die "the mount ${mount} is ${#mount} bytes: ${what} under it would take ${#deepest} of a unix socket path's 107; choose a mount at most $(( ${#mount} - (${#deepest} - 107) )) bytes long"
  fi
}

# acc_vmm_accounts: each VMM runs under an account of its own (its base plus its process id) in
# the group agentrun.sysusers.conf makes, and opens /dev/userfaultfd through that group. A host
# without the group, or without the account of the nodes' children, gets them from the sysusers
# file (as agentrund --setup-host would), and the
# device is given to the group, mode 0660. Prints nothing on standard output, which a drill keeps
# for its own report.
acc_vmm_accounts() {
  local group="${ACC_VMM_GROUP:-agentrun-vmm}" sysusers="${ACC_TREE}/deploy/systemd/agentrun.sysusers.conf"
  if ! getent group "${group}" > /dev/null || ! getent passwd agentrun-build > /dev/null; then
    command -v systemd-sysusers > /dev/null \
      || acc_die "the host lacks the ${group} group or the agentrun-build account, and making them needs systemd-sysusers (or agentrund --setup-host, a drill's --prepare-host)"
    # An absolute path: a relative one is looked for in sysusers.d, not here.
    systemd-sysusers "${sysusers}" >&2 || acc_die "systemd-sysusers refused ${sysusers}"
  fi
  getent group "${group}" > /dev/null || acc_die "the host has no ${group} group after ${sysusers}"
  getent passwd agentrun-build > /dev/null || acc_die "the host has no agentrun-build account after ${sysusers}"
  if [[ -c /dev/userfaultfd && "$(stat -c %G:%a /dev/userfaultfd)" != "${group}:660" ]]; then
    chgrp "${group}" /dev/userfaultfd && chmod 0660 /dev/userfaultfd \
      || acc_die "cannot give /dev/userfaultfd to ${group}"
  fi
}

# ----------------------------------------------------------------------------------------------
# The scratch filesystem and what must not survive it. What this run made is recorded here as it
# is made (ACC_SCRATCH_IMAGE, ACC_SCRATCH_MOUNT, ACC_SCRATCH_BINDS); the teardown reads those
# records and nothing else.

# acc_scratch_create <image> <mount> <size> [fs]: the scratch filesystem of ACC_SCRATCH_FS
# (ext4, as a node runs on) unless fs says otherwise.
acc_scratch_create() {
  acc_scratch_create_fs "$1" "$2" "$3" "${4:-${ACC_SCRATCH_FS:-ext4}}"
}

# acc_scratch_create_fs <image> <mount> <size> [fs]: makes <image> (which must not exist; a name
# without a directory goes under ACC_SCRATCH_DIR), formats it ext4 or xfs (whose reflinks a node
# uses only to copy less) with its tables written up front, and mounts it at <mount> (absent or an
# empty directory) through a loop that reads and writes the image directly. Sets
# ACC_SCRATCH_MOUNT, ACC_MOUNT and ACC_RUN_DIR (<mount>/run, where every pid file goes).
# ACC_SCRATCH_PREALLOCATE=1 allocates the image's blocks up front. A drill cannot run without its
# scratch, so every failure here dies (and the drill's EXIT trap removes what was made).
acc_scratch_create_fs() {
  local image="$1" mount="${2%/}" size="$3" fs="${4:-${ACC_SCRATCH_FS:-ext4}}" loop
  [[ -n "${image}" && -n "${mount}" && -n "${size}" ]] || acc_die "acc_scratch_create needs <image> <mount> <size> [fs]"
  [[ -z "${ACC_SCRATCH_MOUNT:-}" ]] || acc_die "this run already has its scratch at ${ACC_SCRATCH_MOUNT}"
  if [[ "${image}" != */* && -n "${ACC_SCRATCH_DIR:-}" ]]; then
    image="${ACC_SCRATCH_DIR%/}/${image}"
  fi
  image="$(realpath -m "${image}")"
  mount="$(realpath -m "${mount}")"
  case "${fs}" in
    ext4 | xfs) ;;
    *) acc_die "a scratch filesystem is ext4 or xfs, not ${fs}" ;;
  esac
  acc_require_host "mkfs.${fs}" losetup
  [[ ! -e "${image}" ]] || acc_die "${image} exists: a scratch image must be new"
  if [[ -e "${mount}" ]]; then
    [[ -d "${mount}" ]] || acc_die "${mount} is not a directory"
    [[ -z "$(ls -A "${mount}")" ]] || acc_die "${mount} is not empty"
    ! mountpoint -q "${mount}" || acc_die "${mount} is a mount point already"
    ACC_SCRATCH_MADE_MOUNT=0
  else
    ACC_SCRATCH_MADE_MOUNT=1
  fi
  acc_require_socket_fit "${mount}"
  mkdir -p "$(dirname "${image}")" || acc_die "cannot make the directory of ${image}"
  if [[ "${ACC_SCRATCH_PREALLOCATE:-0}" == 1 ]]; then
    # A sparse loop backing can allocate the backing filesystem's metadata under the memory cgroup
    # of the VMM whose write reached it; its extents reserved before any VMM starts keep that
    # allocation out of every guest's allowance.
    fallocate -l "${size}" "${image}" || { rm -f "${image}"; acc_die "cannot preallocate ${image}"; }
  else
    truncate -s "${size}" "${image}" || { rm -f "${image}"; acc_die "cannot make ${image}"; }
  fi
  ACC_SCRATCH_IMAGE="${image}"
  # The inode tables and the journal are written now: initialised lazily, they would be written in
  # the background while the run measures.
  case "${fs}" in
    ext4) mkfs.ext4 -q -F -m 0 -E nodiscard,lazy_itable_init=0,lazy_journal_init=0 "${image}" ;;
    xfs) mkfs.xfs -q -f -m reflink=1 "${image}" ;;
  esac || { rm -f "${image}"; ACC_SCRATCH_IMAGE=""; acc_die "mkfs.${fs} failed on ${image}"; }
  # A drill sets its teardown after its scratch exists, so each failure from here on undoes what
  # this call made before it dies.
  mkdir -p "${mount}" || { rm -f "${image}"; ACC_SCRATCH_IMAGE=""; acc_die "cannot make the mount point ${mount}"; }
  if ! mount -o loop,noatime "${image}" "${mount}"; then
    rm -f "${image}"
    ACC_SCRATCH_IMAGE=""
    (( ACC_SCRATCH_MADE_MOUNT )) && rmdir "${mount}" 2>/dev/null
    acc_die "cannot mount ${image} at ${mount}"
  fi
  # The loop reads and writes its image directly, as a disk would. A buffered loop writes each
  # block again into the image's page cache, charged to the cgroup that wrote it and allocated
  # without I/O, so the kernel cannot reclaim it: a VMM held to its memory that writes its memory
  # file is ended.
  loop="$(findmnt -n -o SOURCE "${mount}")"
  losetup --direct-io=on "${loop}" 2>/dev/null
  if [[ "$(cat "/sys/block/${loop#/dev/}/loop/dio" 2>/dev/null)" != 1 ]]; then
    umount "${mount}"
    rm -f "${image}"
    ACC_SCRATCH_IMAGE=""
    (( ACC_SCRATCH_MADE_MOUNT )) && rmdir "${mount}" 2>/dev/null
    acc_die "${loop:-the loop} does not read ${image} directly: the filesystem under it must take O_DIRECT at the loop's 512-byte sectors"
  fi
  ACC_SCRATCH_MOUNT="${mount}"
  ACC_SCRATCH_FS_TYPE="${fs}"
  ACC_MOUNT="${mount}"
  ACC_RUN_DIR="${mount}/run"
  mkdir -p "${ACC_RUN_DIR}"
  export ACC_SCRATCH_MOUNT ACC_MOUNT ACC_RUN_DIR
  if [[ -n "${ACC_REPORT_DIR:-}" ]]; then
    acc_ublk_devices > "${ACC_REPORT_DIR}/ublk-before.tsv"
    ACC_UBLK_SINCE="$(date +%s)"
  fi
  acc_note "the scratch: ${fs}, ${size}, ${image} at ${mount} ($(findmnt -n -o SOURCE "${mount}"))"
}

# acc_disk_of <path>: the disk a path is on: the disk under its partition, or the filesystem's own
# source where that is a whole disk, a loop device or memory.
acc_disk_of() {
  local source parent
  source="$(findmnt -n -o SOURCE -T "$1" 2>/dev/null | head -n 1)" || return 1
  source="${source%%[*}"
  if [[ "${source}" == /dev/* ]]; then
    parent="$(lsblk -n -o PKNAME "${source}" 2>/dev/null | head -n 1)"
    if [[ -n "${parent// /}" ]]; then
      printf '/dev/%s\n' "${parent// /}"
      return 0
    fi
  fi
  printf '%s\n' "${source}"
}

# acc_scratch_bind <name> <dir> <fs>: makes <dir>, which must not exist, on a filesystem of that
# type (and no other of this run's binds' filesystem), and binds it at <mount>/<name>. The bind is
# undone and the directory removed by acc_scratch_destroy.
acc_scratch_bind() {
  local name="$1" dir fs="$3" type device bind
  [[ -n "${ACC_SCRATCH_MOUNT:-}" ]] || { echo "acc_scratch_bind needs the scratch first" >&2; return 1; }
  dir="$(realpath -m "$2")"
  [[ ! -e "${dir}" ]] || { echo "${dir} exists: a bound directory must be new" >&2; return 1; }
  type="$(findmnt -n -o FSTYPE -T "$(dirname "${dir}")" 2>/dev/null | head -n 1)"
  [[ "${type}" == "${fs}" ]] || { echo "${dir} would be on ${type:-no filesystem}, not ${fs}" >&2; return 1; }
  device="$(stat -c %d "$(dirname "${dir}")")"
  for bind in ${ACC_SCRATCH_BINDS[@]+"${ACC_SCRATCH_BINDS[@]}"}; do
    if [[ "$(stat -c %d "${bind#*$'\t'}")" == "${device}" ]]; then
      echo "${dir} shares a filesystem with ${bind#*$'\t'}: no two of a run's directories share one" >&2
      return 1
    fi
  done
  mkdir "${dir}" || return 1
  mkdir -p "${ACC_SCRATCH_MOUNT}/${name}"
  mount --bind "${dir}" "${ACC_SCRATCH_MOUNT}/${name}" || { rmdir "${dir}"; return 1; }
  ACC_SCRATCH_BINDS+=("${ACC_SCRATCH_MOUNT}/${name}"$'\t'"${dir}")
  acc_note "bound ${dir} (${fs}, $(acc_disk_of "${dir}")) at ${ACC_SCRATCH_MOUNT}/${name}"
}

# acc_process_names_mount <pid>: whether a process names the scratch mount in its command line, or
# works under it (its working directory, root or executable).
acc_process_names_mount() {
  local pid="$1" mount="${ACC_SCRATCH_MOUNT:-}" arg link
  [[ -n "${mount}" && -d "/proc/${pid}" ]] || return 1
  while IFS= read -r arg; do
    [[ "${arg}" == *"${mount}"* ]] && return 0
  done < <(_acc_proc_args "${pid}")
  for link in cwd root exe; do
    arg="$(readlink "/proc/${pid}/${link}" 2>/dev/null)" || continue
    [[ "${arg}" == "${mount}" || "${arg}" == "${mount}/"* ]] && return 0
  done
  return 1
}

# Sends a signal to pids and waits up to secs for them to go; prints those left.
_acc_signal_wait() {
  local signal="$1" secs="$2" pid left
  shift 2
  for pid in "$@"; do kill "-${signal}" "${pid}" 2>/dev/null; done
  local deadline=$(( $(acc_now_ms) + secs * 1000 ))
  while :; do
    left=()
    for pid in "$@"; do
      [[ -d "/proc/${pid}" && "$(_acc_proc_state "${pid}")" != Z ]] && left+=("${pid}")
    done
    (( ${#left[@]} == 0 || $(acc_now_ms) >= deadline )) && break
    sleep 0.2
  done
  # Nothing at all when none is left: printf with no argument still prints its newline.
  if (( ${#left[@]} > 0 )); then printf '%s\n' "${left[@]}"; fi
}

# acc_kill_on_scratch <binary>...: guests outlive their node by design, and so does the remote
# process serving them, so a run that stopped its node can still hold the mount. Kills each
# process running one of the binaries that names the scratch or works under it.
acc_kill_on_scratch() {
  [[ -n "${ACC_SCRATCH_MOUNT:-}" ]] || return 0
  local -a binaries=() found=() left=()
  local binary proc pid exe
  for binary in "$@"; do
    [[ -n "${binary}" ]] && binaries+=("$(readlink -f "${binary}")")
  done
  (( ${#binaries[@]} > 0 )) || return 0
  for proc in /proc/[0-9]*; do
    pid="${proc#/proc/}"
    exe="$(readlink "${proc}/exe" 2>/dev/null)" || continue
    exe="${exe% (deleted)}"
    for binary in "${binaries[@]}"; do
      if [[ "${exe}" == "${binary}" ]] && acc_process_names_mount "${pid}"; then
        found+=("${pid}")
        break
      fi
    done
  done
  (( ${#found[@]} > 0 )) || return 0
  acc_note "${#found[@]} process(es) still run from the scratch: ${found[*]}; ending them"
  mapfile -t left < <(_acc_signal_wait TERM 10 "${found[@]}")
  if (( ${#left[@]} > 0 )); then
    mapfile -t left < <(_acc_signal_wait KILL 10 "${left[@]}")
  fi
  (( ${#left[@]} == 0 )) || acc_fail "processes on the scratch outlived SIGKILL: ${left[*]}"
}

# Ends the mount servers of the nodes on the scratch: each outlives its node by design and holds its
# directory. The node's own record names one by its pid and its start time, so a pid that another
# process has since is left alone.
_acc_end_mount_servers() {
  local record pid started stat
  local -a found=() left=() fields=()
  while IFS= read -r record; do
    pid="$(sed -nE 's/^[[:space:]]*"pid": *([0-9]+),?$/\1/p' "${record}")"
    started="$(sed -nE 's/^[[:space:]]*"start_time": *([0-9]+),?$/\1/p' "${record}")"
    [[ -n "${pid}" && -n "${started}" ]] || continue
    stat="$(cat "/proc/${pid}/stat" 2>/dev/null)" || continue
    # The fields after the command's name, which may hold spaces: the start time is the 22nd of all.
    read -r -a fields <<< "${stat##*) }"
    [[ "${fields[19]:-}" == "${started}" ]] && found+=("${pid}")
  done < <(find "${ACC_SCRATCH_MOUNT}" -xdev -path '*/mount-server/daemon.json' -type f 2>/dev/null)
  (( ${#found[@]} > 0 )) || return 0
  acc_note "${#found[@]} mount server(s) still run from the scratch: ${found[*]}; ending them"
  mapfile -t left < <(_acc_signal_wait TERM 10 "${found[@]}")
  if (( ${#left[@]} > 0 )); then
    mapfile -t left < <(_acc_signal_wait KILL 10 "${left[@]}")
  fi
  (( ${#left[@]} == 0 )) || acc_fail "mount servers on the scratch outlived SIGKILL: ${left[*]}"
}

# Ends every process this run recorded a pid file for that still runs, and takes its units off.
_acc_end_recorded() {
  [[ -d "${ACC_RUN_DIR:-}" ]] || return 0
  local file name
  for file in "${ACC_RUN_DIR}"/*.unit; do
    [[ -f "${file}" ]] || continue
    name="$(basename "${file}" .unit)"
    acc_stop_net_unit "${name}" >/dev/null
  done
  for file in "${ACC_RUN_DIR}"/*.pid; do
    [[ -f "${file}" ]] || continue
    name="$(basename "${file}" .pid)"
    if acc_alive "${name}"; then
      acc_note "${name} still runs at the scratch's end; ending it"
      acc_stop "${name}" 10 >/dev/null
    fi
  done
}

# acc_stop_egress_workers: egress workers outlive the control process by design. Only the units
# named by the group records on this run's scratch are stopped; no host-wide unit is touched. Each
# unit's journal is kept as <report>/<unit>.log.
acc_stop_egress_workers() {
  [[ -n "${ACC_SCRATCH_MOUNT:-}" && -d "${ACC_SCRATCH_MOUNT}" ]] || return 0
  local record unit
  local -a units=()
  while IFS= read -r -d '' record; do
    unit="$(acc_json "${record}" unit 2>/dev/null)" || { acc_fail "the egress group record ${record} names no unit"; continue; }
    if [[ ! "${unit}" =~ ^agentrun-egress-[0-9a-f]{16}-[0-9a-f]{32}\.service$ ]]; then
      acc_fail "the egress group record ${record} names ${unit}, not an egress worker unit"
      continue
    fi
    units+=("${unit}")
  done < <(find "${ACC_SCRATCH_MOUNT}" -path '*/egress-workers/groups/*.json' -type f -print0 2>/dev/null)
  (( ${#units[@]} > 0 )) || return 0
  command -v systemctl >/dev/null 2>&1 || { acc_fail "egress worker records name ${#units[@]} unit(s), and the host has no systemctl"; return 1; }
  acc_note "stopping ${#units[@]} egress worker unit(s) this run's records name"
  for unit in "${units[@]}"; do
    if [[ -n "${ACC_REPORT_DIR:-}" ]]; then
      journalctl -u "${unit}" --no-pager -o short-iso-precise > "${ACC_REPORT_DIR}/${unit}.log" 2>&1 || true
    fi
    systemctl stop "${unit}" 2>/dev/null || true
    systemctl reset-failed "${unit}" 2>/dev/null || true
    if systemctl is-active --quiet "${unit}" 2>/dev/null; then
      acc_fail "the egress worker unit ${unit} did not stop"
    fi
  done
}

# acc_scratch_destroy <vmm-binary> [helper...]: kills what is left on the scratch (VMMs and
# helpers naming it, the nodes' mount servers, and every process this run recorded), stops this run's egress worker units,
# undoes this run's binds, then unmounts; a busy mount fails the run and is left mounted rather
# than detached lazily. The image is removed once unmounted.
acc_scratch_destroy() {
  local mount="${ACC_SCRATCH_MOUNT:-}" try bind holders
  if [[ -z "${mount}" ]]; then
    [[ -n "${ACC_SCRATCH_IMAGE:-}" ]] && rm -f "${ACC_SCRATCH_IMAGE}"
    return 0
  fi
  acc_kill_on_scratch "$@"
  _acc_end_mount_servers
  _acc_end_recorded
  acc_stop_egress_workers
  local index
  for (( index = ${#ACC_SCRATCH_BINDS[@]} - 1; index >= 0; index-- )); do
    bind="${ACC_SCRATCH_BINDS[index]}"
    if umount "${bind%%$'\t'*}" 2>/dev/null; then
      rm -rf --one-file-system "${bind#*$'\t'}"
    else
      acc_fail "the bind ${bind%%$'\t'*} is busy: $(fuser -vm "${bind%%$'\t'*}" 2>&1 | tr '\n' ' ')"
      return 1
    fi
  done
  ACC_SCRATCH_BINDS=()
  for try in 1 2 3 4 5 6 7 8 9 10; do
    umount "${mount}" 2>/dev/null && break
    sleep 1
  done
  if mountpoint -q "${mount}"; then
    holders="$(fuser -vm "${mount}" 2>&1 | tr '\n' ' ')"
    acc_fail "the scratch ${mount} is busy and stays mounted: ${holders}"
    return 1
  fi
  [[ -n "${ACC_SCRATCH_IMAGE:-}" ]] && rm -f "${ACC_SCRATCH_IMAGE}"
  [[ "${ACC_SCRATCH_MADE_MOUNT:-0}" == 1 ]] && rmdir "${mount}" 2>/dev/null
  acc_note "the scratch ${mount} is unmounted and its image removed"
  ACC_SCRATCH_MOUNT=""
  ACC_SCRATCH_IMAGE=""
  _acc_ublk_end
}

# A ublk device that the run made and that nobody serves stays until the host's next start: it is
# this run's fault, found here and not by whoever counts the host's devices next.
_acc_ublk_end() {
  local left
  [[ -n "${ACC_UBLK_SINCE:-}" && -n "${ACC_REPORT_DIR:-}" ]] || return 0
  acc_ublk_devices > "${ACC_REPORT_DIR}/ublk-after.tsv"
  left="$(acc_ublk_left "${ACC_REPORT_DIR}/ublk-before.tsv" "${ACC_UBLK_SINCE}" "${ACC_REPORT_DIR}/ublk-after.tsv" \
    2>> "${ACC_REPORT_DIR}/ublk-others.log" | tr '\n' ' ')"
  ACC_UBLK_SINCE=""
  [[ -z "${left}" ]] || acc_fail "the host keeps ublk devices that this run made and nobody holds: ${left}(ublk-after.tsv)"
}

# acc_stage_tools <tools> <mount>: puts the tools drive and its attestation (<tools>.manifest) on
# the run's scratch, read-only, and names the copy in ACC_TOOLS.
acc_stage_tools() {
  local tools="$1" mount="${2:-${ACC_SCRATCH_MOUNT:-}}" dir copy
  [[ -f "${tools}" ]] || { echo "the tools drive ${tools} does not exist" >&2; return 1; }
  [[ -f "${tools}.manifest" ]] || { echo "the tools drive ${tools} has no ${tools}.manifest beside it" >&2; return 1; }
  [[ -n "${mount}" ]] || { echo "acc_stage_tools needs the scratch" >&2; return 1; }
  dir="${mount}/tools"
  copy="${dir}/$(basename "${tools}")"
  mkdir -p "${dir}" || return 1
  cp --reflink=auto "${tools}" "${copy}" && cp --reflink=auto "${tools}.manifest" "${copy}.manifest" || return 1
  chmod 0444 "${copy}" "${copy}.manifest" || return 1
  ACC_TOOLS="${copy}"
  export ACC_TOOLS
}

# ----------------------------------------------------------------------------------------------
# Processes: start, wait, stop. A process this run starts is recorded as <run>/<name>.pid (with
# its start time, so a reused pid is never taken for it) and <run>/<name>.log-path; one run as a
# unit also as <run>/<name>.unit.

# Closes, in a child about to exec, every descriptor the run holds a lock through, so no process
# it starts (and no VMM that outlives one) inherits a claim.
_acc_close_held() {
  local fd
  for fd in ${ACC_SLOT_FDS[@]+"${ACC_SLOT_FDS[@]}"} ${ACC_CLAIM_FD:+"${ACC_CLAIM_FD}"}; do
    exec {fd}>&-
  done
}

_acc_need_run_dir() {
  [[ -n "${ACC_RUN_DIR:-}" ]] || acc_die "$1: the run has no run directory yet (make the scratch first)"
  mkdir -p "${ACC_RUN_DIR}"
}

_acc_pid_of() {
  local name="$1" pid ticks
  [[ -f "${ACC_RUN_DIR:-/nonexistent}/${name}.pid" ]] || return 1
  read -r pid ticks < "${ACC_RUN_DIR}/${name}.pid" || return 1
  [[ "${pid}" =~ ^[0-9]+$ ]] || return 1
  if [[ -n "${ticks:-}" && "$(_acc_proc_ticks "${pid}" 2>/dev/null)" != "${ticks}" ]]; then
    return 1
  fi
  printf '%s\n' "${pid}"
}

_acc_record_pid() {
  local name="$1" pid="$2"
  printf '%s %s\n' "${pid}" "$(_acc_proc_ticks "${pid}" 2>/dev/null)" > "${ACC_RUN_DIR}/${name}.pid"
}

# _acc_forget <name> <record>...: removes records of a process (pid, unit).
_acc_forget() {
  local name="${1:?}" what
  shift
  for what in "$@"; do
    if [[ -f "${ACC_RUN_DIR:?}/${name}.${what}" ]]; then
      rm -f -- "${ACC_RUN_DIR:?}/${name:?}.${what:?}"
    fi
  done
}

# The last lines of a process's log.
_acc_log_tail() {
  local name="$1" lines="${2:-3}" log
  log="$(cat "${ACC_RUN_DIR:-/nonexistent}/${name}.log-path" 2>/dev/null)" || return 0
  [[ -f "${log}" ]] || return 0
  acc_log_plain "${log}" | tail -n "${lines}" | tr '\n' ' '
}

# acc_start <name> <log> <command...>: starts the command under nohup, appending to the log, and
# records its pid. ACC_CPUS, when set, is the CPU list the process and everything it starts runs
# on; ACC_NOFILE is its descriptor limit.
acc_start() {
  local name="$1" log="$2"
  shift 2
  _acc_need_run_dir "acc_start ${name}"
  mkdir -p "$(dirname "${log}")"
  local -a cpus=()
  [[ -n "${ACC_CPUS:-}" ]] && cpus=(taskset -c "${ACC_CPUS}")
  local core="${_ACC_CORE_LIMIT:-}"
  (
    _acc_close_held
    ulimit -n "${ACC_NOFILE:-1048576}" 2>/dev/null || true
    [[ -n "${core}" ]] && ulimit -c "${core}" 2>/dev/null
    exec nohup ${cpus[@]+"${cpus[@]}"} "$@" >> "${log}" 2>&1 < /dev/null
  ) &
  local pid=$!
  sleep 0.05
  _acc_record_pid "${name}" "${pid}"
  printf '%s\n' "${log}" > "${ACC_RUN_DIR}/${name}.log-path"
  _acc_forget "${name}" unit
}

# acc_unit_bounds <unit file>: the unit's bound as a setpriv prefix in ACC_BOUNDS: no new
# privileges when the unit says so, and the capability bounding set it lists. Empty with
# ACC_UNIT_BOUNDS=0.
acc_unit_bounds() {
  local unit="$1" line caps="" nnp=0 cap
  ACC_BOUNDS=()
  [[ "${ACC_UNIT_BOUNDS:-1}" == 1 ]] || return 0
  [[ -f "${unit}" ]] || acc_die "the unit file ${unit} is missing"
  while IFS= read -r line; do
    case "${line}" in
      CapabilityBoundingSet=*)
        for cap in ${line#CapabilityBoundingSet=}; do
          cap="${cap#CAP_}"
          caps+="${caps:+,}+${cap,,}"
        done
        ;;
      NoNewPrivileges=yes | NoNewPrivileges=true) nnp=1 ;;
    esac
  done < "${unit}"
  ACC_BOUNDS=(setpriv)
  (( nnp )) && ACC_BOUNDS+=(--no-new-privs)
  [[ -n "${caps}" ]] && ACC_BOUNDS+=(--bounding-set "-all,${caps}")
  (( ${#ACC_BOUNDS[@]} > 1 )) || ACC_BOUNDS=()
}

_acc_oom_adjust() {
  local pid
  pid="$(_acc_pid_of "$1")" || return 0
  printf '%s\n' "$2" > "/proc/${pid}/oom_score_adj" 2>/dev/null || true
}

_acc_add_config() {
  local config
  config="$(realpath -m "$1")"
  case " ${ACC_OWN_CONFIGS} " in
    *" ${config} "*) ;;
    *) ACC_OWN_CONFIGS="${ACC_OWN_CONFIGS:+${ACC_OWN_CONFIGS} }${config}" ;;
  esac
  export ACC_OWN_CONFIGS
}

# acc_node_record <log> <command...>: records the names of the node a command starts, from the
# configuration its --config names, as <log>.names: "<node id>\t<system dir>\t<data dir>", then
# the config, its run directory and every data directory. The teardown reads this record after
# the scratch, and the config on it, are gone.
acc_node_record() {
  local log="$1" config="" previous="" word names
  shift
  for word in "$@"; do
    [[ "${previous}" == --config ]] && config="${word}"
    [[ "${word}" == --config=* ]] && config="${word#--config=}"
    previous="${word}"
  done
  [[ -n "${config}" ]] || acc_die "acc_node_record: the command names no --config: $*"
  config="$(realpath -m "${config}")"
  names="$(_acc_toml names "${config}" 2>&1)" || acc_die "acc_node_record: ${names}"
  mkdir -p "$(dirname "${log}")"
  {
    sed -n 1p <<< "${names}"
    printf 'config\t%s\n' "${config}"
    printf 'run_dir\t%s\n' "$(sed -n 2p <<< "${names}")"
    printf 'data_dirs\t%s\n' "$(sed -n 3p <<< "${names}")"
  } > "${log}.names"
  _acc_add_config "${config}"
}

# acc_node_names <log|config>: "<node id>\t<system dir>\t<data dir>" of the node a log's record or
# a config names.
acc_node_names() {
  local source="$1" names
  if [[ -f "${source}.names" ]]; then
    head -n 1 "${source}.names"
    return 0
  fi
  [[ -f "${source}" ]] || return 1
  names="$(_acc_toml names "${source}" 2>/dev/null)" || return 1
  head -n 1 <<< "${names}"
}

# A value of a log's record (config, run_dir, data_dirs).
_acc_record_value() {
  local log="$1" key="$2"
  [[ -f "${log}.names" ]] || return 1
  awk -F'\t' -v key="${key}" '$1 == key { sub(/^[^\t]*\t/, ""); print; found = 1 } END { exit !found }' "${log}.names"
}

# acc_start_node <name> <log> <command...>: the control process, under its unit's bound
# (agentrund.service), its node's names recorded for the teardown. The host's VMM group and its
# grant of /dev/userfaultfd are made first where missing (acc_vmm_accounts).
acc_start_node() {
  local name="$1" log="$2"
  shift 2
  acc_vmm_accounts
  acc_node_record "${log}" "$@"
  acc_unit_bounds "${ACC_TREE}/deploy/systemd/agentrund.service"
  acc_start "${name}" "${log}" ${ACC_BOUNDS[@]+"${ACC_BOUNDS[@]}"} "$@"
  _acc_oom_adjust "${name}" -500
}

# acc_start_remote <node> <log> <agentrund> <config> [index]: the remote process, as its unit runs
# it (its bound, no core, RUST_LOG from ACC_REMOTE_LOG, MALLOC_CONF from ACC_REMOTE_MALLOC_CONF).
# A node is three processes, as its three systemd units are.
acc_start_remote() {
  local node="$1" log="$2" agentrund="$3" config="$4" run_dir binary
  _acc_add_config "${config}"
  run_dir="$(acc_toml_get "${config}" node run_dir /run/agentrun)"
  run_dir="${run_dir%/}"
  binary="$(readlink -f "${agentrund}")"
  ACC_REMOTE_BIN["${run_dir}"]="${binary}"
  mkdir -p "${run_dir}"
  printf '%s\n' "${binary}" > "${run_dir}/.acc-remote-binary"
  printf '%s\n' "$@" > "${run_dir}/.acc-remote-start"
  acc_unit_bounds "${ACC_TREE}/deploy/systemd/agentrund-remote.service"
  local -a environment=(env "RUST_LOG=${ACC_REMOTE_LOG:-agentrun=info,warn}")
  [[ -n "${ACC_REMOTE_MALLOC_CONF:-}" ]] && environment+=("MALLOC_CONF=${ACC_REMOTE_MALLOC_CONF}")
  _ACC_CORE_LIMIT=0 acc_start "${node}-remote" "${log}" ${ACC_BOUNDS[@]+"${ACC_BOUNDS[@]}"} \
    "${environment[@]}" "${agentrund}" remote --config "${config}"
  _acc_oom_adjust "${node}-remote" -500
}

# acc_start_net <node> <log> <agentrund> <config> [index]: the network process. With
# ACC_NET_UNIT=1 it runs under the deployed unit file (acc_start_net_unit); otherwise bare, as the
# unit would run it: as the node's network account (network.native.net_uid) with the unit's
# ambient capabilities and bound, its own directory <run>/net made for it.
acc_start_net() {
  if [[ "${ACC_NET_UNIT:-0}" == 1 ]]; then
    acc_start_net_unit "$@"
    return
  fi
  local node="$1" log="$2" agentrund="$3" config="$4" run_dir uid
  _acc_add_config "${config}"
  run_dir="$(acc_toml_get "${config}" node run_dir /run/agentrun)"
  uid="$(acc_toml_get "${config}" network.native net_uid "")"
  acc_unit_bounds "${ACC_TREE}/deploy/systemd/agentrund-net.service"
  local -a prefix=(${ACC_BOUNDS[@]+"${ACC_BOUNDS[@]}"})
  mkdir -p "${run_dir}/net"
  if [[ "${uid}" =~ ^[0-9]+$ ]] && (( uid != 0 )); then
    chown "${uid}:${uid}" "${run_dir}/net"
    chmod 0700 "${run_dir}/net"
    (( ${#prefix[@]} > 0 )) || prefix=(setpriv)
    prefix+=(--reuid "${uid}" --regid "${uid}" --clear-groups
      --inh-caps +net_bind_service,+dac_override --ambient-caps +net_bind_service,+dac_override)
  fi
  acc_start "${node}-net" "${log}" ${prefix[@]+"${prefix[@]}"} \
    env "RUST_LOG=${ACC_NET_LOG:-agentrun=info,warn}" "${agentrund}" net --config "${config}"
  _acc_oom_adjust "${node}-net" -500
}

# The plane's network account, made for a unit-run network process.
_acc_plane_account() {
  printf 'agentrun-net-p%s\n' "$1"
}

# _acc_plane_account_uid <plane>: the uid of the plane's network account, made through
# systemd-sysusers (uid 64980 + plane) where the host lacks it; it stays on the host. Every node
# runs its egress workers as its network account through systemd, which starts a unit only as an
# account the host has.
_acc_plane_account_uid() {
  local plane="$1" account uid entries
  account="$(_acc_plane_account "${plane}")"
  if ! uid="$(id -u "${account}" 2>/dev/null)"; then
    command -v systemd-sysusers >/dev/null 2>&1 || acc_die "the host has no systemd-sysusers to make ${account}"
    mkdir -p "${ACC_SLOT_DIR}"
    entries="${ACC_SLOT_DIR}/sysusers-${account}.$$.conf"
    printf 'u %s %d "AgentRun acceptance network process, plane %d" - -\n' \
      "${account}" "$(( ACC_PLANE_UID_BASE + plane ))" "${plane}" > "${entries}"
    systemd-sysusers "${entries}" >/dev/null 2>&1
    rm -f -- "${entries:?}"
    uid="$(id -u "${account}" 2>/dev/null)" || acc_die "systemd-sysusers made no account ${account}"
  fi
  printf '%s\n' "${uid}"
}

# acc_net_unit_prepare [config] [index]: names the network process's account before any process
# starts (a running node's configuration check compares a process's start with its file's last
# change). With ACC_NET_UNIT=1 the plane's account (uid 64980 + plane, made through
# systemd-sysusers where the host lacks it; it stays on the host) becomes network.native.net_uid.
acc_net_unit_prepare() {
  local config="${1:-${ACC_LAST_PLANE_CONFIG:-}}" index="${2:-${ACC_LAST_PLANE_INDEX:-0}}" plane uid
  [[ "${ACC_NET_UNIT:-0}" == 1 ]] || return 0
  [[ -n "${config}" ]] || acc_die "acc_net_unit_prepare: no node file (run acc_native_plane first)"
  [[ "${ACC_SLOT:-}" =~ ^[0-9]+$ ]] || acc_die "acc_net_unit_prepare runs after acc_slot_claim"
  plane=$(( ACC_SLOT + index ))
  uid="$(_acc_plane_account_uid "${plane}")" || exit 1
  acc_toml_set "${config}" network.native net_uid "${uid}"
}

# The lines of the deployed network unit, made this node's.
_acc_net_unit_text() {
  local config="$1" log="$2" executable="$3" account="$4" run_dir="$5" system_dir="$6" line data secret
  while IFS= read -r line; do
    case "${line}" in
      ExecStart=* | User=* | Group=* | ReadWritePaths=* | LogsDirectory* | WantedBy=* | "[Install]") ;;
      "[Service]")
        printf '%s\n' "${line}"
        printf 'ExecStart=%s net --config %s\n' "${executable}" "${config}"
        printf 'User=%s\nGroup=%s\n' "${account}" "$(id -gn "${account}")"
        printf 'ReadWritePaths=%s\n' "${run_dir}/net"
        printf 'Environment=RUST_LOG=%s\n' "${ACC_NET_LOG:-agentrun=info,warn}"
        printf 'StandardOutput=append:%s\nStandardError=append:%s\n' "${log}" "${log}"
        printf 'TemporaryFileSystem=%s:ro\nBindReadOnlyPaths=%s/vms\n' "${system_dir}" "${system_dir}"
        while IFS= read -r data; do
          [[ -n "${data}" && "${data}" != "${system_dir}" ]] && printf 'TemporaryFileSystem=%s:ro\n' "${data}"
        done < <(acc_toml_get "${config}" node data_dirs "[]" \
          | python3 -I -c 'import json, sys; [print(d) for d in json.load(sys.stdin)]')
        for secret in admin_token_file control_token_file ticket_seed_file; do
          secret="$(acc_toml_get "${config}" auth "${secret}" "")"
          [[ -n "${secret}" ]] && printf 'InaccessiblePaths=-%s\n' "${secret}"
        done
        for secret in "node node_token_file" "tls key_file" "mounts credentials_dir"; do
          secret="$(acc_toml_get "${config}" ${secret} "")"
          [[ -n "${secret}" ]] && printf 'InaccessiblePaths=-%s\n' "${secret}"
        done
        acc_toml_get "${config}" auth tenants "[]" | python3 -I -c '
import json, sys
for tenant in json.load(sys.stdin):
    if tenant.get("token_file"):
        print("InaccessiblePaths=-" + tenant["token_file"])'
        ;;
      *) printf '%s\n' "${line}" ;;
    esac
  done < "${ACC_TREE}/deploy/systemd/agentrund-net.service"
}

# acc_start_net_unit <node> <log> <agentrund> <config> [index]: the network process under the
# deployed unit file: the unit's own lines with this node's executable (a copy under
# /usr/local/libexec/accnet/<unit>/, which a hot upgrade may replace), file, account, directories
# and log. Recorded as <run>/<node>-net.unit.
acc_start_net_unit() {
  local node="$1" log="$2" agentrund="$3" config="$4" node_id run_dir uid account unit dir system_dir pid
  _acc_need_run_dir "acc_start_net_unit ${node}"
  command -v systemctl >/dev/null 2>&1 || acc_die "ACC_NET_UNIT=1 needs systemd; ACC_NET_UNIT=0 runs the network process bare"
  config="$(realpath -m "${config}")"
  _acc_add_config "${config}"
  node_id="$(acc_toml_get "${config}" node node_id "")"
  [[ "${node_id}" =~ ^[a-z0-9-]+$ ]] || acc_die "${config} names no node id"
  run_dir="$(acc_toml_get "${config}" node run_dir /run/agentrun)"
  system_dir="$(acc_toml_get "${config}" node system_dir /var/lib/agentrun)"
  uid="$(acc_toml_get "${config}" network.native net_uid "")"
  account="$(getent passwd "${uid}" | cut -d: -f1)"
  [[ -n "${account}" ]] || acc_die "the network account ${uid:-(none)} of ${config} has no passwd entry: run acc_net_unit_prepare"
  unit="accnet-${node_id}.service"
  dir="/usr/local/libexec/accnet/${unit}"
  install -D -m 0755 "${agentrund}" "${dir}/agentrund" || acc_die "cannot install ${dir}/agentrund"
  mkdir -p "${run_dir}/net" "$(dirname "${log}")"
  chown "${uid}:$(id -g "${account}")" "${run_dir}/net"
  chmod 0700 "${run_dir}/net"
  # The VMs' directory, as the shipped tmpfiles entry makes it before any unit starts: the unit
  # binds it over the empty file system it mounts on the system directory, and a unit started
  # before the control process ever ran would otherwise see no guest's vsock socket.
  [[ -d "${system_dir}/vms" ]] || install -d -m 0711 "${system_dir}/vms" \
    || acc_die "cannot make ${system_dir}/vms for the unit ${unit}"
  _acc_net_unit_text "${config}" "${log}" "${dir}/agentrund" "${account}" "${run_dir}" "${system_dir}" \
    > "/run/systemd/system/${unit}"
  systemctl daemon-reload || acc_die "systemctl daemon-reload failed"
  systemctl reset-failed "${unit}" 2>/dev/null || true
  printf '%s\n' "${unit}" > "${ACC_RUN_DIR}/${node}-net.unit"
  printf '%s\n' "${log}" > "${ACC_RUN_DIR}/${node}-net.log-path"
  if ! systemctl start "${unit}"; then
    echo "the unit ${unit} did not start: $(systemctl status --no-pager "${unit}" 2>&1 | tail -n 3 | tr '\n' ' ')" >&2
    return 1
  fi
  pid="$(systemctl show -p MainPID --value "${unit}")"
  [[ "${pid}" =~ ^[1-9][0-9]*$ ]] && _acc_record_pid "${node}-net" "${pid}"
  return 0
}

# acc_stop_net_unit <process> [secs]: stops a unit-run process and takes its unit off the host:
# the unit file, its installed executable and the run's records. Status 2 when the unit's stop
# had to kill it.
acc_stop_net_unit() {
  local name="$1" unit result status=0
  [[ -f "${ACC_RUN_DIR:-/nonexistent}/${name}.unit" ]] || return 0
  unit="$(< "${ACC_RUN_DIR}/${name}.unit")"
  if [[ ! "${unit}" =~ ^accnet-[a-z0-9-]+\.service$ ]]; then
    acc_fail "the unit record of ${name} names ${unit}, which this run does not make"
    return 1
  fi
  systemctl stop "${unit}" 2>/dev/null || true
  result="$(systemctl show -p Result --value "${unit}" 2>/dev/null)"
  [[ "${result}" == timeout ]] && status=2
  # The unit keeps its listeners across a stop: a node stopped for good gives them up here, or
  # the service manager would hold their ports for a unit no file names.
  systemctl clean --what=fdstore "${unit}" 2>/dev/null || true
  rm -f -- "/run/systemd/system/${unit:?}"
  systemctl daemon-reload 2>/dev/null || true
  systemctl reset-failed "${unit}" 2>/dev/null || true
  rm -rf -- "/usr/local/libexec/accnet/${unit:?}"
  _acc_forget "${name}" unit pid
  return "${status}"
}

# acc_alive <name>: whether a recorded process runs: systemd answers while a .unit record exists,
# else the pid file (with its start time) does.
acc_alive() {
  local name="$1" pid state unit
  if [[ -f "${ACC_RUN_DIR:-/nonexistent}/${name}.unit" ]]; then
    unit="$(< "${ACC_RUN_DIR}/${name}.unit")"
    systemctl is-active --quiet "${unit}" 2>/dev/null
    return
  fi
  pid="$(_acc_pid_of "${name}")" || return 1
  state="$(_acc_proc_state "${pid}")" || return 1
  [[ "${state}" != Z && "${state}" != X ]]
}

# acc_reload <name>: asks a process to reload (SIGHUP; a unit through systemctl reload).
acc_reload() {
  local name="$1" pid
  if [[ -f "${ACC_RUN_DIR:-/nonexistent}/${name}.unit" ]]; then
    systemctl reload "$(< "${ACC_RUN_DIR}/${name}.unit")"
    return
  fi
  pid="$(_acc_pid_of "${name}")" || { echo "${name} does not run" >&2; return 1; }
  kill -HUP "${pid}"
}

# acc_stop <name> [secs]: SIGTERM, then up to secs (60) for the process to end, then SIGKILL.
# Status 2 when it had to be killed.
acc_stop() {
  local name="$1" secs="${2:-60}" pid deadline waited
  if [[ -f "${ACC_RUN_DIR:-/nonexistent}/${name}.unit" ]]; then
    acc_stop_net_unit "${name}" "${secs}"
    return
  fi
  pid="$(_acc_pid_of "${name}")" || return 0
  if ! acc_alive "${name}"; then
    _acc_forget "${name}" pid
    return 0
  fi
  kill -TERM "${pid}" 2>/dev/null
  deadline=$(( $(acc_now_ms) + secs * 1000 ))
  while acc_alive "${name}"; do
    if (( $(acc_now_ms) >= deadline )); then
      kill -KILL "${pid}" 2>/dev/null
      waited=0
      while acc_alive "${name}" && (( waited < 50 )); do
        sleep 0.2
        waited=$(( waited + 1 ))
      done
      wait "${pid}" 2>/dev/null
      _acc_forget "${name}" pid
      return 2
    fi
    sleep 0.2
  done
  wait "${pid}" 2>/dev/null
  _acc_forget "${name}" pid
  return 0
}

# acc_crash <name>: ends a process with SIGKILL, as a crash or the kernel's memory killer does: it
# runs none of its shutdown.
acc_crash() {
  local name="$1" pid
  pid="$(_acc_pid_of "${name}")" || return 0
  mapfile -t _ < <(_acc_signal_wait KILL 10 "${pid}")
  wait "${pid}" 2>/dev/null
  _acc_forget "${name}" pid
}

# acc_stop_checked <name> [secs]: acc_stop, failing the run when the process had to be killed (a
# node that ignores SIGTERM skips its own shutdown) or its log ends in a panic.
acc_stop_checked() {
  local name="$1" secs="${2:-60}" status=0
  acc_stop "${name}" "${secs}" || status=$?
  if (( status == 2 )); then
    acc_fail "${name} did not end within ${secs} s of SIGTERM and was killed: it skipped its own shutdown"
  fi
  acc_check_exit_log "${name}"
  return "${status}"
}

# acc_check_exit_log <name>: fails the run when a process's log ends in a panic: nothing was logged
# after it, which is what a panic during shutdown looks like.
acc_check_exit_log() {
  local name="$1" log verdict
  log="$(cat "${ACC_RUN_DIR:-/nonexistent}/${name}.log-path" 2>/dev/null)" || return 0
  [[ -f "${log}" ]] || return 0
  verdict="$(acc_log_plain "${log}" | awk '
    /panicked at/ { panic = $0; after = 0; next }
    panic != "" && /^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T/ { after = 1 }
    END { if (panic != "" && !after) print panic }')"
  if [[ -n "${verdict}" ]]; then
    acc_fail "${name}'s log ends in a panic: ${verdict}"
    return 1
  fi
  return 0
}

# acc_port_free <port>: nothing listens on the port, TCP or UDP.
acc_port_free() {
  local port="$1"
  [[ -z "$(ss -H -l -n -t -u "( sport = :${port} )" 2>/dev/null)" ]]
}

# acc_reachable <host:port|[v6]:port> [secs]: a TCP connect succeeds within secs (5).
acc_reachable() {
  local target="$1" secs="${2:-5}" host port
  port="${target##*:}"
  host="${target%:*}"
  host="${host#[}"
  host="${host%]}"
  [[ -n "${host}" && "${port}" =~ ^[0-9]+$ ]] || return 1
  timeout "${secs}" bash -c 'exec 3<>"/dev/tcp/$1/$2"' _ "${host}" "${port}" 2>/dev/null
}

# acc_wait_port <port> <name> [secs]: the port listens, while the process runs.
acc_wait_port() {
  local port="$1" name="$2" secs="${3:-60}" deadline
  deadline=$(( $(acc_now_ms) + secs * 1000 ))
  while :; do
    [[ -n "$(ss -H -l -n -t "( sport = :${port} )" 2>/dev/null)" ]] && return 0
    if ! acc_alive "${name}"; then
      echo "${name} ended before it listened on ${port}: $(_acc_log_tail "${name}")" >&2
      return 1
    fi
    if (( $(acc_now_ms) >= deadline )); then
      echo "${name} did not listen on ${port} within ${secs} s: $(_acc_log_tail "${name}")" >&2
      return 1
    fi
    sleep 0.2
  done
}

# acc_wait_ready <port> <name> [secs]: listening is not serving. The node answers everything but
# health with a retryable 503 until its inventory ends, so this waits for GET /readyz to answer
# 200.
acc_wait_ready() {
  local port="$1" name="$2" secs="${3:-120}" deadline code
  deadline=$(( $(acc_now_ms) + secs * 1000 ))
  while :; do
    code="$(curl -s -o /dev/null -w '%{http_code}' --max-time 2 "http://127.0.0.1:${port}/readyz" 2>/dev/null)"
    [[ "${code}" == 200 ]] && return 0
    if ! acc_alive "${name}"; then
      echo "${name} ended before it was ready: $(_acc_log_tail "${name}")" >&2
      return 1
    fi
    if (( $(acc_now_ms) >= deadline )); then
      echo "${name} was not ready within ${secs} s (readyz answered ${code:-nothing}): $(_acc_log_tail "${name}")" >&2
      return 1
    fi
    sleep 0.25
  done
}

# acc_wait_templates <log> [secs]: a node serves before it holds the templates its file names, and
# refuses a start of one until then. Waits (300 s) for the last start of the node with this log to
# have registered them all; status 1 with why one did not.
acc_wait_templates() {
  local log="$1" secs="${2:-300}" deadline line
  deadline=$(( $(acc_now_ms) + secs * 1000 ))
  while :; do
    line="$(acc_log_plain "${log}" | awk '
      /logging initialized/ { line = "" }
      /the node file.s templates are registered/ { line = $0 }
      END { print line }')"
    if [[ "${line}" =~ held=([0-9]+)\ configured=([0-9]+) ]]; then
      (( BASH_REMATCH[1] == BASH_REMATCH[2] )) && return 0
      echo "the node holds ${BASH_REMATCH[1]} of the ${BASH_REMATCH[2]} templates its file names: $(acc_log_plain "${log}" \
        | grep 'a configured template' | tail -1 | cut -c1-400)" >&2
      return 1
    fi
    if (( $(acc_now_ms) >= deadline )); then
      echo "the node registered no template of its file within ${secs} s: $(tail -1 "${log}" | cut -c1-300)" >&2
      return 1
    fi
    sleep 0.2
  done
}

# acc_wait_remote <run-dir> <name> [secs]: the remote process serves and has reopened what an
# earlier one held: its channel answers "serving".
acc_wait_remote() {
  local run_dir="$1" name="$2" secs="${3:-120}" deadline
  deadline=$(( $(acc_now_ms) + secs * 1000 ))
  while :; do
    acc_remote_ask "${run_dir}" serving >/dev/null 2>&1 && return 0
    if ! acc_alive "${name}"; then
      echo "${name} ended before it served: $(_acc_log_tail "${name}")" >&2
      return 1
    fi
    if (( $(acc_now_ms) >= deadline )); then
      echo "${name} did not serve within ${secs} s: $(_acc_log_tail "${name}")" >&2
      return 1
    fi
    sleep 0.25
  done
}

# acc_wait_net <run-dir> <name> [secs]: the network process's channel socket is bound and
# listening, which it is only once every listener is.
acc_wait_net() {
  local run_dir="$1" name="$2" secs="${3:-60}" deadline socket
  socket="${run_dir%/}/net/net.sock"
  deadline=$(( $(acc_now_ms) + secs * 1000 ))
  while :; do
    if [[ -S "${socket}" ]] && ss -H -x -l 2>/dev/null | grep -F " ${socket} " > /dev/null; then
      return 0
    fi
    if ! acc_alive "${name}"; then
      echo "${name} ended before it bound ${socket}: $(_acc_log_tail "${name}")" >&2
      return 1
    fi
    if (( $(acc_now_ms) >= deadline )); then
      echo "${name} did not bind ${socket} within ${secs} s: $(_acc_log_tail "${name}")" >&2
      return 1
    fi
    sleep 0.2
  done
}

# ----------------------------------------------------------------------------------------------
# The remote process's channel. Its one client is the node's own binary, so no script speaks its
# protocol: every ask goes through the agentrund that started the process.

# acc_remote_ask <run-dir> <ask>: asks the remote process of a run directory (serving,
# close-backings) through the binary that started it.
acc_remote_ask() {
  local run_dir="${1%/}" ask="$2" binary
  binary="${ACC_REMOTE_BIN[${run_dir}]:-}"
  if [[ -z "${binary}" && -f "${run_dir}/.acc-remote-binary" ]]; then
    binary="$(< "${run_dir}/.acc-remote-binary")"
  fi
  [[ -n "${binary}" && -x "${binary}" ]] || { echo "no agentrund of this run started a remote process at ${run_dir}" >&2; return 1; }
  timeout "${ACC_REMOTE_ASK_SECS:-120}" "${binary}" remote-ask --socket "${run_dir}/remote.sock" "${ask}"
}

# acc_remote_serving <run-dir>: whether the remote process serves.
acc_remote_serving() {
  acc_remote_ask "$1" serving
}

# acc_close_backings <run-dir>: what a teardown runs once the node's guests are gone and before its
# remote process stops: the remote process closes every backing, then releases the devices it
# stocked. One that was killed left its devices to the next process of its node, and no process
# comes after a drill: it is started once more, here, and takes them back. A device that a record
# of the node still names afterwards fails the run. Skipped where no remote process of this run
# listens and none was started.
acc_close_backings() {
  local run_dir="${1%/}" out left system_dir="" word
  local -a start=()
  if [[ -f "${run_dir}/.acc-remote-start" ]]; then
    while IFS= read -r word; do start+=("${word}"); done < "${run_dir}/.acc-remote-start"
  fi
  if (( ${#start[@]} > 0 )) && ! acc_alive "${start[0]}-remote"; then
    acc_note "${start[0]}'s remote process has ended: another one takes back the devices it left"
    acc_start_remote "${start[@]}"
    if ! out="$(acc_wait_remote "${run_dir}" "${start[0]}-remote" 120 2>&1)"; then
      acc_fail "no remote process takes back the devices that ${start[0]}'s left: ${out//$'\n'/ }"
      return 1
    fi
  fi
  if [[ ! -S "${run_dir}/remote.sock" ]]; then
    acc_note "no remote process listens at ${run_dir}: no backing to close"
    return 0
  fi
  if ! out="$(acc_remote_ask "${run_dir}" close-backings 2>&1)"; then
    acc_fail "the remote process at ${run_dir} did not close its backings: ${out//$'\n'/ }"
    return 1
  fi
  acc_note "the remote process at ${run_dir} closed its backings${out:+: ${out//$'\n'/ }}"
  (( ${#start[@]} > 0 )) && system_dir="$(acc_toml_get "${start[3]}" node system_dir "")"
  [[ -n "${system_dir}" ]] || return 0
  left="$(acc_recorded_devices "${system_dir}" "${run_dir}")"
  if [[ -n "${left}" ]]; then
    acc_fail "the remote process at ${run_dir} closed its backings and left devices: ${left//$'\n'/; }"
    return 1
  fi
}

# acc_recorded_devices <system-dir> <run-dir>: the ublk devices of this host that the records of
# a node name, as "<number> <record>": those added ahead of demand, in its system directory, and
# the started ones, in its run directory.
acc_recorded_devices() {
  python3 -I - "$1" "$2" "${ACC_DEV_DIR:-/dev}" <<'PY'
import json, os, sys

system, run, devices = sys.argv[1:4]

found = []
for top, name in ((system, "device-stock"), (run, "started-disks")):
    path = os.path.join(top, name)
    for record in os.listdir(path) if os.path.isdir(path) else []:
        if record.isdigit():
            found.append((int(record), os.path.join(name, record)))
for parent, _, files in os.walk(os.path.join(run, "shared")):
    if "device.json" not in files:
        continue
    path = os.path.join(parent, "device.json")
    try:
        with open(path) as handle:
            number = json.load(handle)["device_id"]
    except (OSError, ValueError, KeyError, TypeError):
        continue
    if isinstance(number, int):
        found.append((number, os.path.relpath(path, run)))
for number, record in sorted(found):
    if os.path.exists(os.path.join(devices, f"ublkc{number}")):
        print(number, record)
PY
}

# ----------------------------------------------------------------------------------------------
# Node names, records and the three leftovers a node keeps by design

# acc_log_plain <log>: a node's log as plain text; its lines carry terminal colour sequences.
acc_log_plain() {
  sed -E $'s/\x1b\\[[0-9;?]*[A-Za-z]//g; s/\x1b\\][^\x07]*\x07//g' "$1"
}

# acc_input_has <fixed text>: standard input holds it. It reads to the end: under `pipefail` a
# `grep -q` that stops at its match fails the check it answers, where its writer still writes.
acc_input_has() {
  local lines
  lines="$(grep -cF -- "$1")"
  (( ${lines:-0} > 0 ))
}

# acc_node_dirs <file> <dir> [more...]: the node's system directory and first data directory,
# then each further data directory (one per disk).
acc_node_dirs() {
  local file="$1" dir="$2" list="" more
  shift 2
  list="\"${dir}\""
  for more in "$@"; do
    [[ -n "${more}" ]] && list+=", \"${more}\""
  done
  acc_toml_set "${file}" node system_dir "\"${dir}\""
  acc_toml_set "${file}" node data_dirs "[${list}]"
}

# The node's cgroup group: agentrun-<node id>-<the first eight hex digits of the SHA-256 of its
# system directory's path>.
_acc_cgroup_group() {
  local node_id="$1" system_dir="$2"
  printf 'agentrun-%s-%s\n' "${node_id}" "$(printf '%s' "${system_dir}" | sha256sum | cut -c1-8)"
}

# _acc_memory_kills <cgroup> <node id>: whether the kernel ended a process of the tree for its
# memory limit. Such a kill reads as a lost owner or as a guest that fails now and then, and its
# counters go with the tree, so they are kept with the report. A drill that provokes one on
# purpose says so in ACC_MEMORY_KILLS_EXPECTED.
_acc_memory_kills() {
  local events="$1/memory.events" node_id="$2" counts
  [[ -r "${events}" ]] || return 0
  [[ -z "${ACC_REPORT_DIR:-}" ]] || cp -- "${events}" "${ACC_REPORT_DIR}/memory-events-${node_id}.txt"
  # The tree's own file counts its descendants too.
  counts="$(awk '($1 == "oom" || $1 == "oom_kill" || $1 == "oom_group_kill") && $2 > 0 { printf "%s%s %s", sep, $1, $2; sep = ", " }' "${events}")"
  [[ -n "${counts}" ]] || return 0
  if [[ -n "${ACC_MEMORY_KILLS_EXPECTED:-}" ]]; then
    acc_note "node ${node_id} reached a memory limit, as this drill provokes: ${counts}"
  else
    acc_fail "node ${node_id} reached a memory limit of its cgroup tree: ${counts}"
  fi
}

# acc_cgroup_tree_destroy <log>: removes the cgroup tree named for the node's id and a digest of
# its system directory, as the log's record names them; whatever still runs in it is this node's
# and is killed first. A process of it that the kernel ended for its memory limit fails the drill.
acc_cgroup_tree_destroy() {
  local log="$1" names node_id system_dir root candidate dir waited
  names="$(acc_node_names "${log}")" || { acc_note "no node is recorded for ${log}: no cgroup tree to remove"; return 0; }
  IFS=$'\t' read -r node_id system_dir _ <<< "${names}"
  [[ -n "${node_id}" && -n "${system_dir}" ]] || return 0
  root=""
  for candidate in "${system_dir}" "$(realpath -m "${system_dir}")"; do
    dir="${ACC_CGROUP_MOUNT:-/sys/fs/cgroup}/$(_acc_cgroup_group "${node_id}" "${candidate}")"
    if [[ -d "${dir}" ]]; then
      root="${dir}"
      break
    fi
  done
  [[ -n "${root}" ]] || return 0
  _acc_memory_kills "${root}" "${node_id}"
  if [[ -n "$(find "${root}" -name cgroup.procs -exec cat {} + 2>/dev/null)" ]]; then
    if [[ -f "${root}/cgroup.kill" ]]; then
      printf '1\n' > "${root}/cgroup.kill" 2>/dev/null
    else
      find "${root}" -name cgroup.procs -exec cat {} + 2>/dev/null | while read -r pid; do kill -KILL "${pid}" 2>/dev/null; done
    fi
    waited=0
    while [[ -n "$(find "${root}" -name cgroup.procs -exec cat {} + 2>/dev/null)" ]] && (( waited < 50 )); do
      sleep 0.1
      waited=$(( waited + 1 ))
    done
  fi
  find "${root}" -depth -type d -exec rmdir {} + 2>/dev/null
  if [[ -d "${root}" ]]; then
    acc_fail "the cgroup tree ${root} of node ${node_id} could not be removed"
    return 1
  fi
  acc_note "removed the cgroup tree ${root} of node ${node_id}"
}

# The hub a node's log names: the line its start logs once it holds its marks and its hub.
_acc_log_hub() {
  local log="$1"
  [[ -f "${log}" ]] || return 1
  acc_log_plain "${log}" | grep -h "the node's marks are claimed and its hub is ensured" | tail -n 1 \
    | sed -n 's/.* hub=\(arhub-[a-z0-9]*\).*/\1/p' | grep .
}

# _acc_hub_left <state> <links> <neighbours> <flows>: what a hub holds that the node's book of slots,
# as GET /v1/network?slots=true gives it, does not account for, or has yet to remove. The three
# others are the listings of `ip` and conntrack(8) in the hub; nothing where the two agree.
_acc_hub_left() {
  python3 -I - "$@" <<'PY'
import json, re, sys
state = json.load(open(sys.argv[1], encoding="utf-8"))
links, neighbours, flows = (open(path, encoding="utf-8").read().splitlines() for path in sys.argv[2:5])
stock, sweep, slots, left = state["stock"], state["sweep"], state["slots"], []
for name in ("building", "attaching", "released", "doomed", "strays"):
    if stock[name]:
        left.append(f"{stock[name]} {name}")
if sweep["waiting"]:
    left.append(f"{sweep['waiting']} that wait for the sweep")
if sweep["apart"]:
    left.append(f"{sweep['apart']} that the kernel did not delete")
tap = re.compile(r"\bat" + re.escape(state["hub"].removeprefix("arhub-")) + r"[0-9a-f]{10}\b")
taps = {found.group() for found in map(tap.search, links) if found}
booked = stock["ready"] + stock["pooled"] + stock["held"]
if len(taps) != booked:
    left.append(f"{len(taps)} TAPs for {booked} slots")
left += [f"no TAP {slot['tap']} of {slot['sandbox']}" for slot in slots if slot["tap"] not in taps]
left += [f"the neighbour {line.strip()}" for line in neighbours if tap.search(line)]
zones = {int(zone) for line in flows for zone in re.findall(r"\bzone=(\d+)", line)} - {0}
strange = sorted(zones - {slot["zone"] for slot in slots})
if strange:
    left.append("flows in the zones " + " ".join(map(str, strange)) + " of no run")
print("; ".join(left[:8]))
PY
}

# acc_hub_settled <label> <command...>: the hub of a node comes to hold the TAPs of the slots in
# the node's book and no other, no neighbour on one, and no flow but those of the runs that hold a
# slot. The command prints GET /v1/network?slots=true&limit=500. Flows are compared where the host
# has conntrack(8).
acc_hub_settled() {
  local label="$1" dir left deadline hub; shift
  dir="$(mktemp -d)"
  deadline=$(( $(acc_now_ms) + ${ACC_HUB_SETTLE_SECS:-60} * 1000 ))
  while :; do
    left="the node did not say what its network holds"
    if "$@" > "${dir}/state" 2>/dev/null && hub="$(acc_json "${dir}/state" hub 2>/dev/null)"; then
      ip -n "${hub}" -o link show > "${dir}/links" 2>/dev/null
      ip -n "${hub}" neigh show nud permanent > "${dir}/neighbours" 2>/dev/null
      : > "${dir}/flows"
      if command -v conntrack > /dev/null 2>&1; then
        ip netns exec "${hub}" conntrack -L > "${dir}/flows" 2>/dev/null
      fi
      left="$(_acc_hub_left "${dir}/state" "${dir}/links" "${dir}/neighbours" "${dir}/flows" 2>&1)"
    fi
    [[ -n "${left}" ]] && (( $(acc_now_ms) < deadline )) || break
    sleep 0.5
  done
  rm -f "${dir}"/{state,links,neighbours,flows}
  rmdir "${dir}"
  if [[ -z "${left}" ]]; then
    acc_pass "${label}: its hub holds what its book of slots says"
  else
    acc_fail "${label}: its hub holds what its book of slots does not say: ${left}"
  fi
}

_acc_nft_has_table() {
  nft list table "$1" "$2" >/dev/null 2>&1
}

# acc_native_net_destroy <log> [config]: removes what a node keeps of its native network by
# design: its policy table ar_policy_<id>, its claim table ar_marks_<id>, its hub arhub-<tag>
# (with the TAPs in it), the namespace its VMMs run in ariso-<tag>, and its uplink av<tag>... and
# any other root link of its tag. The id comes from the log's record or the config, the tag from
# the hub its log names.
acc_native_net_destroy() {
  local log="$1" config="${2:-}" names node_id="" hub tag table namespace link failed=0
  if names="$(acc_node_names "${log}" 2>/dev/null)" || { [[ -n "${config}" ]] && names="$(acc_node_names "${config}" 2>/dev/null)"; }; then
    node_id="${names%%$'\t'*}"
  fi
  hub="$(_acc_log_hub "${log}" 2>/dev/null)" || hub=""
  if [[ -z "${node_id}" && -z "${hub}" ]]; then
    acc_note "neither ${log} nor ${config:-a config} names a node: no native network to remove"
    return 0
  fi
  if [[ -n "${node_id}" ]] && command -v nft >/dev/null 2>&1; then
    for table in "ar_policy_${node_id}" "ar_marks_${node_id}"; do
      if _acc_nft_has_table inet "${table}"; then
        nft delete table inet "${table}" || { acc_fail "cannot delete the table inet ${table}"; failed=1; }
      fi
    done
  fi
  if [[ -n "${hub}" ]] && command -v ip >/dev/null 2>&1; then
    tag="${hub#arhub-}"
    for namespace in "arhub-${tag}" "ariso-${tag}"; do
      if ip netns list 2>/dev/null | awk '{ print $1 }' | grep -qxF "${namespace}"; then
        ip netns delete "${namespace}" || { acc_fail "cannot delete the namespace ${namespace}"; failed=1; }
      fi
    done
    while read -r link; do
      if [[ ${#link} -eq 15 && ( "${link}" == "av${tag}"* || "${link}" == "at${tag}"* ) ]]; then
        # A root end leaves by itself once its namespace's end is gone, which the kernel does
        # after the namespace's delete returns: only a link still there failed to go.
        ip link delete "${link}" 2>/dev/null || ! ip link show "${link}" > /dev/null 2>&1 \
          || { acc_fail "cannot delete the link ${link}"; failed=1; }
      fi
    done < <(ip -o link show 2>/dev/null | awk -F': ' '{ sub(/@.*/, "", $2); print $2 }')
  fi
  (( failed == 0 )) && acc_note "removed the native network of node ${node_id:-?}${hub:+ (${hub})}"
  return "${failed}"
}

# ----------------------------------------------------------------------------------------------
# Credentials. Every credential file here is unpadded base64url.

# acc_b64url [file]: unpadded base64url of a file's bytes (standard input without one).
acc_b64url() {
  if [[ $# -gt 0 ]]; then
    base64 -w 0 < "$1"
  else
    base64 -w 0
  fi | tr '+/' '-_' | tr -d '=\n'
  printf '\n'
}

# acc_secret <path>: 32 random bytes as unpadded base64url, mode 0600, with no line end.
acc_secret() {
  local path="$1" text
  mkdir -p "$(dirname "${path}")"
  text="$(head -c 32 /dev/urandom | acc_b64url)"
  ( umask 077; printf '%s' "${text}" > "${path}" ) || return 1
  chmod 0600 "${path}"
}

# A credential stem without a directory goes under ACC_SECRETS, or the scratch's secrets.
_acc_secret_path() {
  local stem="$1"
  if [[ "${stem}" == */* ]]; then
    printf '%s\n' "${stem}"
  elif [[ -n "${ACC_SECRETS:-}" ]]; then
    printf '%s/%s\n' "${ACC_SECRETS%/}" "${stem}"
  elif [[ -n "${ACC_SCRATCH_MOUNT:-}" ]]; then
    printf '%s/secrets/%s\n' "${ACC_SCRATCH_MOUNT}" "${stem}"
  else
    return 1
  fi
}

# acc_ed25519 <stem>: an Ed25519 key: <stem>-seed holds the 32-byte seed a signer takes (0600),
# <stem>-pub the 32-byte public key a verifier lists, each unpadded base64url.
acc_ed25519() {
  local stem key
  stem="$(_acc_secret_path "$1")" || { echo "acc_ed25519 $1: no directory for it (set ACC_SECRETS)" >&2; return 1; }
  mkdir -p "$(dirname "${stem}")"
  key="$(openssl genpkey -algorithm ed25519 -outform PEM 2>/dev/null)" || { echo "openssl makes no Ed25519 key" >&2; return 1; }
  ( umask 077
    openssl pkey -outform DER <<< "${key}" | tail -c 32 | acc_b64url | tr -d '\n' > "${stem}-seed" ) || return 1
  openssl pkey -pubout -outform DER <<< "${key}" | tail -c 32 | acc_b64url | tr -d '\n' > "${stem}-pub" || return 1
  chmod 0600 "${stem}-seed"
  chmod 0644 "${stem}-pub"
}

# acc_uuid_v7: a version 7 UUID as 32 lowercase hex digits with no hyphens, as AgentRun spells
# every UUID.
acc_uuid_v7() {
  local ms random
  ms="$(acc_now_ms)"
  random="$(od -An -N10 -tx1 /dev/urandom | tr -d ' \n')"
  printf '%012x7%s%x%s\n' "${ms}" "${random:0:3}" "$(( 8 | (16#${random:3:1} & 3) ))" "${random:4:15}"
}

# acc_ticket_keys <config> <secrets> [kid]: the node's own ticket key: an Ed25519 pair as
# <secrets>/ticket-seed and <secrets>/ticket-pub, the example's ticket keys dropped, and
# ticket_seed_file, ticket_kid (local-1) and ticket_keys set in [auth].
acc_ticket_keys() {
  local config="$1" secrets="${2%/}" kid="${3:-local-1}"
  acc_ed25519 "${secrets}/ticket" || acc_die "cannot make the node's ticket key in ${secrets}"
  acc_toml_drop "${config}" auth.ticket_keys
  acc_toml_set "${config}" auth ticket_seed_file "\"${secrets}/ticket-seed\""
  acc_toml_set "${config}" auth ticket_kid "\"${kid}\""
  acc_toml_set "${config}" auth ticket_keys "[{ kid = \"${kid}\", public_key_file = \"${secrets}/ticket-pub\" }]"
}

# ----------------------------------------------------------------------------------------------
# HTTP and metrics helpers

# acc_http <method> <url> <token-file|-> [json-body] [out-file]: one request; prints the status
# code, the body to out-file (or discarded).
acc_http() {
  local method="$1" url="$2" token="${3:--}" body="${4:-}" out="${5:-/dev/null}"
  local -a args=(-sS -o "${out}" -w '%{http_code}' -X "${method}" --max-time "${ACC_HTTP_SECS:-60}")
  [[ "${token}" != - ]] && args+=(-H "Authorization: Bearer $(cat "${token}")")
  [[ -n "${body}" ]] && args+=(-H 'content-type: application/json' --data "${body}")
  curl "${args[@]}" ${ACC_CURL_ARGS[@]+"${ACC_CURL_ARGS[@]}"} "${url}"
}

# acc_metric <url> <token-file|-> <series>: one series' value from a Prometheus exposition
# (read as `$1 == name { print $2 }`); status 1 when absent.
acc_metric() {
  local url="$1" token="${2:--}" series="$3"
  local -a args=(-sS --max-time 30)
  [[ "${token}" != - ]] && args+=(-H "Authorization: Bearer $(cat "${token}")")
  curl "${args[@]}" "${url}" | awk -v name="${series}" '$1 == name { print $2; found = 1 } END { exit !found }'
}

# acc_metrics_url <config> <remote|network|control>: the base URL a process of the node serves
# its metrics on ("/metrics" follows): [remote] or [network] metrics_listen, or the control API.
acc_metrics_url() {
  local config="$1" process="$2" listen
  case "${process}" in
    remote) listen="$(acc_toml_get "${config}" remote metrics_listen "")" ;;
    network | net) listen="$(acc_toml_get "${config}" network metrics_listen "")" ;;
    control | node) listen="$(acc_toml_get "${config}" api listen "")" ;;
    *) echo "acc_metrics_url: no process ${process}" >&2; return 2 ;;
  esac
  [[ -n "${listen}" ]] || { echo "${config} names no metrics listener of the ${process} process" >&2; return 1; }
  listen="${listen/0.0.0.0/127.0.0.1}"
  printf 'http://%s\n' "${listen}"
}

# acc_exit_mark <process...>: notes which of the run's processes run as the teardown begins, and
# when: each of them owes the exit snapshot of its metrics, written after this mark.
acc_exit_mark() {
  local name
  ACC_EXITING=()
  [[ -d "${ACC_RUN_DIR:-/nonexistent}" ]] || return 0
  for name in "$@"; do
    if acc_alive "${name}"; then ACC_EXITING+=("${name}"); fi
  done
  : > "${ACC_RUN_DIR}/exit-mark"
}

# acc_check_exit_snapshot <process> <what> <file> <report-dir> <family...>: the process wrote the
# exit snapshot of its metrics to file at the stop the teardown asked, it is a valid exposition,
# and it declares every family named. A process that did not run as the teardown began owes none.
acc_check_exit_snapshot() {
  local name="$1" what="$2" file="$3" dir="$4"
  shift 4
  if [[ " ${ACC_EXITING[*]-} " != *" ${name} "* ]]; then
    acc_skip "${what}'s exit metrics snapshot: it did not run as the teardown began"
    return 0
  fi
  if [[ ! -s "${file}" || ! "${file}" -nt "${ACC_RUN_DIR}/exit-mark" ]]; then
    acc_fail "${what} wrote no exit metrics snapshot at ${file}"
    return 1
  fi
  mkdir -p "${dir}/metrics"
  cp -- "${file}" "${dir}/metrics/${name}-exit.prom"
  if python3 -I "${ACC_LIB_DIR}/validate-exposition.py" "${file}" "$@" > "${dir}/metrics/${name}-exit.log" 2>&1; then
    acc_pass "${what} wrote a valid exit metrics snapshot ($(tail -n 1 "${dir}/metrics/${name}-exit.log"))"
  else
    acc_fail "${what}'s exit metrics snapshot is not valid: $(tail -n 2 "${dir}/metrics/${name}-exit.log" | tr '\n' ' ')"
    return 1
  fi
}

# acc_ublk_devices: every ublk device of the host as "<number>\t<made, epoch>\t<who holds it>",
# `-` where nobody does, after a line of headings.
acc_ublk_devices() {
  local device made holders
  printf 'device\tmade_s\tholders\n'
  for device in "${ACC_DEV_DIR:-/dev}"/ublkc*; do
    [[ -e "${device}" ]] || continue
    made="$(stat -c %Z "${device}" 2>/dev/null || echo 0)"
    holders="$(fuser "${device}" 2>/dev/null | tr -s ' ' '\n' | grep -E '^[0-9]+$' | tr '\n' ',' | sed 's/,$//')"
    printf '%s\t%s\t%s\n' "${device##*/ublkc}" "${made}" "${holders:--}"
  done
}

# acc_ublk_left <before> <since-epoch> <after>: the numbers of the devices of the list <after> that
# the list <before> has not, that were made at or after since and that nobody holds: what a run left
# behind. Any other new device is another tenant's of this host, named on standard error: check the
# times before believing a leak.
acc_ublk_left() {
  awk -F '\t' -v since="$2" '
    FILENAME == ARGV[1] { if (FNR > 1) before[$1 "\t" $2] = 1; next }
    FNR > 1 && !(($1 "\t" $2) in before) {
      if ($2 >= since && $3 == "-") print $1
      else printf "not this run'"'"'s: ublk %s made at %s held by %s\n", $1, $2, $3 > "/dev/stderr"
    }' "$1" "$3"
}

# ----------------------------------------------------------------------------------------------
# Overlay roots and templates. A Linux guest starts only on an overlay root, on either backend, so
# a template's ext4 image becomes one: its tree as the one layer of an OCI layout, built by
# agentrun-oci-template into an EROFS lower and an ext4 upper, encoded by agentrun-remote-image
# encode-overlay for the tenant ACC_OVERLAY_TENANT. A node reads the encoded objects as a
# complete-local origin: the root's origin is the directory of its manifest, read with no table of
# the node file.

# The OCI layout of an ext4 image's tree, one uncompressed layer.
_acc_oci_layout() {
  local image="$1" layout="$2" mnt status=0
  mnt="$(mktemp -d "${layout}.mnt.XXXXXX")" || return 1
  mount -o ro,loop,noload "${image}" "${mnt}" 2>/dev/null || mount -o ro,loop "${image}" "${mnt}" \
    || { rmdir "${mnt}"; echo "cannot mount ${image}" >&2; return 1; }
  mkdir -p "${layout}/blobs/sha256"
  tar --numeric-owner --xattrs --xattrs-include='*' --acls -C "${mnt}" -cf "${layout}/layer.tar" . || status=1
  umount "${mnt}"
  rmdir "${mnt}"
  (( status == 0 )) || { echo "cannot read the tree of ${image}" >&2; return 1; }
  python3 -I -c '
import hashlib, json, os, sys
layout = sys.argv[1]
arch = {"x86_64": "amd64", "aarch64": "arm64"}.get(os.uname().machine, os.uname().machine)
def blob(data, name=None):
    digest = hashlib.sha256()
    if name:
        with open(name, "rb") as handle:
            for chunk in iter(lambda: handle.read(1 << 20), b""):
                digest.update(chunk)
        size = os.path.getsize(name)
        os.replace(name, os.path.join(layout, "blobs", "sha256", digest.hexdigest()))
    else:
        digest.update(data)
        size = len(data)
        with open(os.path.join(layout, "blobs", "sha256", digest.hexdigest()), "wb") as handle:
            handle.write(data)
    return "sha256:" + digest.hexdigest(), size
layer, layer_size = blob(None, os.path.join(layout, "layer.tar"))
config = json.dumps({
    "architecture": arch, "os": "linux",
    "config": {"Env": ["PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"]},
    "rootfs": {"type": "layers", "diff_ids": [layer]},
    "history": [{"created_by": "the template image, as one layer"}],
}, sort_keys=True).encode()
config_digest, config_size = blob(config)
manifest = json.dumps({
    "schemaVersion": 2, "mediaType": "application/vnd.oci.image.manifest.v1+json",
    "config": {"mediaType": "application/vnd.oci.image.config.v1+json", "digest": config_digest, "size": config_size},
    "layers": [{"mediaType": "application/vnd.oci.image.layer.v1.tar", "digest": layer, "size": layer_size}],
}, sort_keys=True).encode()
manifest_digest, manifest_size = blob(manifest)
with open(os.path.join(layout, "index.json"), "w") as handle:
    json.dump({"schemaVersion": 2, "mediaType": "application/vnd.oci.image.index.v1+json", "manifests": [{
        "mediaType": "application/vnd.oci.image.manifest.v1+json", "digest": manifest_digest, "size": manifest_size,
        "annotations": {"org.opencontainers.image.ref.name": "base"},
        "platform": {"architecture": arch, "os": "linux"}}]}, handle)
with open(os.path.join(layout, "oci-layout"), "w") as handle:
    json.dump({"imageLayoutVersion": "1.0.0"}, handle)
' "${layout}"
}

# acc_overlay_root <ext4 image> <work dir> <bin> [upper size]: turns the image into an encoded
# overlay root under <work dir> (which must not exist) and sets ACC_OVERLAY_OBJECTS (the
# complete-local origin), ACC_OVERLAY_MANIFEST (<objects>/<manifest digest>, what a template
# names) and ACC_OVERLAY_REPORT (the encoder's report). The upper's size defaults to the image's.
# With AGENTRUN_OVERLAY_CACHE, a root encoded before from the same bytes, tenant and size is
# copied from the cache rather than built again.
acc_overlay_root() {
  local image="$1" work="${2%/}" bin="${3%/}" size="${4:-}" key="" cache="${AGENTRUN_OVERLAY_CACHE:-}"
  local tenant="${ACC_OVERLAY_TENANT:-accept01}"
  [[ -f "${image}" ]] || { echo "the template image ${image} does not exist" >&2; return 1; }
  [[ ! -e "${work}" ]] || { echo "${work} exists: an overlay root is built into a new directory" >&2; return 1; }
  if [[ -z "${size}" ]]; then
    size="$(stat -c %s "${image}")"
    size=$(( (size + 4095) / 4096 * 4096 ))
  fi
  if [[ -n "${cache}" ]]; then
    key="$(printf '%s:%s:%s' "$(_acc_sha256 "${image}")" "${tenant}" "${size}" | sha256sum | cut -c1-32)"
    if [[ -f "${cache}/${key}/report.json" ]]; then
      cp -a --reflink=auto "${cache}/${key}" "${work}" || return 1
      _acc_overlay_found "${work}"
      return
    fi
  fi
  mkdir -p "${work}" || return 1
  _acc_oci_layout "${image}" "${work}/layout" || return 1
  _acc_overlay_make "${work}" "${work}/layout" "${size}" "${bin}" "${tenant}" --reference base || return 1
  rm -rf -- "${work:?}/layout"
  if [[ -n "${cache}" ]]; then
    mkdir -p "${cache}"
    (
      exec {lock}>>"${cache}/.lock"
      flock "${lock}"
      if [[ ! -e "${cache}/${key}" ]]; then
        cp -a --reflink=auto "${work}" "${cache}/.${key}.$$" && mv -T "${cache}/.${key}.$$" "${cache}/${key}"
      fi
    )
  fi
  _acc_overlay_found "${work}"
}

# acc_android_root <OCI layout> <work dir> <bin> [upper size]: as acc_overlay_root, for the one image
# of a layout that holds Android: its root's document names the Android runtime. The template's disk
# is checked with e2fsck as well, since Android writes all of its /data to it.
acc_android_root() {
  local layout="$1" work="${2%/}" bin="${3%/}" size="${4:-8G}" upper
  local tenant="${ACC_OVERLAY_TENANT:-accept01}"
  [[ -f "${layout}/index.json" ]] || { echo "${layout} is no OCI layout" >&2; return 1; }
  [[ ! -e "${work}" ]] || { echo "${work} exists: an overlay root is built into a new directory" >&2; return 1; }
  mkdir -p "${work}" || return 1
  ACC_OVERLAY_RUNTIME='{"platform":{"os":"android","architecture":"x86_64"},"boot":{"kind":"linux_kernel"}}' \
    _acc_overlay_make "${work}" "${layout}" "${size}" "${bin}" "${tenant}" || return 1
  upper="${work}/template/$(acc_json "${work}/template.json" upper file)"
  e2fsck -fn "${upper}" > "${work}/e2fsck.log" 2>&1 \
    || { echo "e2fsck finds the template's disk damaged: $(tail -n 2 "${work}/e2fsck.log" | tr '\n' ' ')" >&2; return 1; }
  _acc_overlay_found "${work}"
}

# acc_android_whole <runner> <sandbox> <when> [prefix]: an Android guest is whole. Asked after each step
# of its life, a boot as well as a restore: what breaks such a guest comes from outside, a service that
# went away or was frozen in an application's place, and no step that tries one thing alone sees it.
# <runner> <sandbox> <command line> runs a line of Android's shell. Android's log of a guest that is not
# whole is kept in the report directory.
acc_android_whole() {
  local run="$1" id="$2" when="$3" prefix="${4:-}" bad=0 found bytes said log
  acc_expect "${prefix}Android reports its boot completed ${when}" 1 \
    "$("${run}" "${id}" 'getprop sys.boot_completed' | tr -d '\r' | tail -n 1)" || bad=1
  # The tool exits with 0 for a service that is not there: what it prints counts.
  found="$("${run}" "${id}" 'for s in SurfaceFlinger input activity; do service check $s; done' \
    | tr -d '\r' | grep -c '^Service .*: found$')"
  acc_expect "${prefix}its composer, its input and its activity service answer ${when}" 3 "${found}" || bad=1
  bytes="$("${run}" "${id}" 'screencap -p | wc -c' | tr -d ' \r' | tail -n 1)"
  if [[ "${bytes}" =~ ^[0-9]+$ ]] && (( bytes > 1000 )); then
    acc_pass "${prefix}a picture is taken ${when} (${bytes} bytes)"
  else
    acc_fail "${prefix}no picture ${when}: ${bytes:-nothing} bytes"
    bad=1
  fi
  # It too exits with 0 when it fails, and then says why.
  said="$("${run}" "${id}" 'input tap 360 640 2>&1; echo "ended $?"' | tr -d '\r' | tr '\n' ' ')"
  acc_expect "${prefix}a tap is taken without a word ${when}" "ended 0 " "${said}" || bad=1
  (( bad )) || return 0
  log="${report_dir:-.}/android-${id}.log"
  "${run}" "${id}" 'logcat -d' >> "${log}"
  acc_note "${prefix}Android's log ${when}: ${log}"
  return 1
}

# acc_android_booted_clean <runner> <sandbox> [prefix]: what a boot shows of the guest's properties and of
# its kernel. The composer compiled no shader ahead, no process ended for want of an OpenGL driver, and
# the kernel found each process whose binder Android asked for.
acc_android_booted_clean() {
  local run="$1" id="$2" prefix="${3:-}" used
  used="$("${run}" "${id}" 'cut -d" " -f14,15 /proc/$(pidof surfaceflinger)/stat' | tr -d '\r' | tail -n 1)"
  if [[ "${used}" =~ ^([0-9]+)\ ([0-9]+)$ ]] && (( BASH_REMATCH[1] + BASH_REMATCH[2] < 300 )); then
    acc_pass "${prefix}the composer took less than 3 s of CPU for the boot ($(( (BASH_REMATCH[1] + BASH_REMATCH[2]) * 10 )) ms)"
  else
    acc_fail "${prefix}the composer took ${used:-an unread number of} ticks of 10 ms for the boot, not less than 300"
  fi
  acc_expect "${prefix}no process of the boot looked in vain for an OpenGL driver" 0 \
    "$("${run}" "${id}" 'logcat -d | grep -c "find an OpenGL ES implementation"' | tr -d '\r' | tail -n 1)"
  acc_expect "${prefix}the kernel refused no freeze for a process that is there" 0 \
    "$("${run}" "${id}" 'dmesg | grep -cE "ioctl c00c620f .* returned -22"' | tr -d '\r' | tail -n 1)"
}

# _acc_overlay_make <work dir> <OCI layout> <upper size> <bin> <tenant> [producer option...]: the
# layout's image as a template (<work>/template, its report template.json) and that as objects
# (<work>/objects, their report report.json), of the runtime ACC_OVERLAY_RUNTIME where it is set.
_acc_overlay_make() {
  local work="$1" layout="$2" size="$3" bin="$4" tenant="$5" built
  shift 5
  built="${work}/template"
  "${bin}/agentrun-oci-template" --layout "${layout}" "$@" --size "${size}" \
    --output "${built}" > "${work}/template.json" 2> "${work}/template.log" \
    || { echo "agentrun-oci-template failed: $(tail -n 2 "${work}/template.log" | tr '\n' ' ')" >&2; return 1; }
  local -a encode=()
  mapfile -t encode < <(python3 -I -c '
import json, os, sys
report = json.load(open(sys.argv[1]))
built = sys.argv[2]
for layer in report["layers"]:
    print("--layer"); print(os.path.join(built, layer["file"]))
if report.get("metadata"):
    print("--metadata"); print(os.path.join(built, report["metadata"]["file"]))
print("--upper"); print(os.path.join(built, report["upper"]["file"]))
for direct in report.get("direct") or []:
    path = direct.get("path") if isinstance(direct, dict) else None
    if path:
        print("--direct"); print(path)
' "${work}/template.json" "${built}") || { echo "the producer's report ${work}/template.json does not read" >&2; return 1; }
  [[ -z "${ACC_OVERLAY_RUNTIME:-}" ]] || encode+=(--runtime "${ACC_OVERLAY_RUNTIME}")
  "${bin}/agentrun-remote-image" encode-overlay "${encode[@]}" --out "${work}/objects" --tenant "${tenant}" \
    > "${work}/report.json" 2> "${work}/encode.log" \
    || { echo "agentrun-remote-image encode-overlay failed: $(tail -n 2 "${work}/encode.log" | tr '\n' ' ')" >&2; return 1; }
}

# acc_root_system: the system the root's document of the overlay root last made names; nothing where
# it names no runtime, which is Linux's.
acc_root_system() {
  python3 -I - "${ACC_OVERLAY_MANIFEST}" <<'PY'
import json
import os
import sys

manifest = sys.argv[1]
with open(manifest, encoding="utf-8") as handle:
    chain = next(blob["digest"] for blob in json.load(handle)["blobs"] if blob["name"] == "chain")
with open(os.path.join(os.path.dirname(manifest), chain), encoding="utf-8") as handle:
    print(((json.load(handle)["root"].get("runtime") or {}).get("platform") or {}).get("os", ""))
PY
}

# acc_overlay_digest <objects dir>: the manifest digest of an overlay root, from the encoder's
# report acc_overlay_root writes beside its objects directory (<work>/report.json). Prints nothing
# and answers status 1 where the report or its manifest is missing.
acc_overlay_digest() {
  local objects="${1%/}" report digest
  report="$(dirname "${objects}")/report.json"
  [[ -f "${report}" ]] || { echo "no encoder's report beside ${objects} (${report})" >&2; return 1; }
  digest="$(acc_json "${report}" manifest_digest 2>/dev/null)"
  [[ -n "${digest}" ]] || { echo "the encoder's report ${report} names no manifest" >&2; return 1; }
  [[ -f "${objects}/${digest}" ]] || { echo "${objects} holds no manifest ${digest}" >&2; return 1; }
  printf '%s\n' "${digest}"
}

_acc_overlay_found() {
  local work="$1" digest
  digest="$(acc_json "${work}/report.json" manifest_digest)" || { echo "the encoder's report names no manifest" >&2; return 1; }
  ACC_OVERLAY_OBJECTS="${work}/objects"
  ACC_OVERLAY_MANIFEST="${ACC_OVERLAY_OBJECTS}/${digest}"
  ACC_OVERLAY_REPORT="${work}/report.json"
  [[ -f "${ACC_OVERLAY_MANIFEST}" ]] || { echo "the encoder wrote no ${ACC_OVERLAY_MANIFEST}" >&2; return 1; }
  export ACC_OVERLAY_OBJECTS ACC_OVERLAY_MANIFEST ACC_OVERLAY_REPORT
}

# acc_overlay_tables <config> <name> [backend]: the node file's tables of a node-local template
# over the overlay root acc_overlay_root made: [remote_block] where absent, and
# [template.artifacts.<name>] (backend from ACC_TEMPLATE_BACKEND, no mounts) with its
# remote_rootfs manifest_path, inserted before the file's first table.
acc_overlay_tables() {
  local config="$1" name="$2" backend="${3:-${ACC_TEMPLATE_BACKEND:-firecracker}}" out
  [[ -n "${ACC_OVERLAY_MANIFEST:-}" ]] || { echo "acc_overlay_tables runs after acc_overlay_root" >&2; return 1; }
  if [[ "$(_acc_toml count "${config}" remote_block)" == 0 ]]; then
    out="$(_acc_toml append "${config}" "[remote_block]" 2>&1)" || { echo "${out}" >&2; return 1; }
  fi
  acc_toml_drop "${config}" "template.artifacts.${name}"
  out="$(_acc_toml prepend "${config}" "[template.artifacts.${name}]
backend = \"${backend}\"
mounts = []

[template.artifacts.${name}.remote_rootfs]
manifest_path = \"${ACC_OVERLAY_MANIFEST}\"" 2>&1)" || { echo "${out}" >&2; return 1; }
}

# acc_overlay_template <config> <name> <ext4 image> <mount> <bin> [upper size]: the image as an
# overlay root under <mount>/overlay-<name>, declared as the node's template <name>.
acc_overlay_template() {
  local config="$1" name="$2" image="$3" mount="${4%/}" bin="$5" size="${6:-}"
  acc_overlay_root "${image}" "${mount}/overlay-${name}" "${bin}" "${size}" || return 1
  acc_overlay_tables "${config}" "${name}" || return 1
  acc_note "the template ${name} is the overlay root ${ACC_OVERLAY_MANIFEST}"
}

# acc_overlay_origin <config> <ext4 image> <mount> <bin> [upper size]: the same conversion,
# declaring no template; only [remote_block] is added where absent. The drill then registers the
# template through the node's admin route with {"rootfs": {"path": ACC_OVERLAY_MANIFEST}}.
acc_overlay_origin() {
  local config="$1" image="$2" mount="${3%/}" bin="$4" size="${5:-}" out
  acc_overlay_root "${image}" "${mount}/overlay-origin" "${bin}" "${size}" || return 1
  if [[ "$(_acc_toml count "${config}" remote_block)" == 0 ]]; then
    out="$(_acc_toml append "${config}" "[remote_block]" 2>&1)" || { echo "${out}" >&2; return 1; }
  fi
  acc_note "the overlay root ${ACC_OVERLAY_MANIFEST} is encoded; no template declares it"
}

# acc_wait_overlay_decoded <log> [secs]: waits (300 s) until the node's decoded store holds an
# image of each size of the overlay root: a node decodes a template's disk some time after it
# starts, and a start before that is served from the chain.
acc_wait_overlay_decoded() {
  local log="$1" secs="${2:-300}" deadline dirs size dir found missing
  [[ -n "${ACC_OVERLAY_REPORT:-}" && -f "${ACC_OVERLAY_REPORT}" ]] || { acc_fail "no overlay root of this run to wait for"; return 1; }
  dirs="$(_acc_record_value "${log}" data_dirs)" || { acc_fail "no node is recorded for ${log}"; return 1; }
  local -a sizes=()
  mapfile -t sizes < <(python3 -I -c '
import json, sys
print("\n".join(sorted({str(image["virtual_size"]) for image in json.load(open(sys.argv[1]))["images"]})))
' "${ACC_OVERLAY_REPORT}")
  deadline=$(( $(acc_now_ms) + secs * 1000 ))
  while :; do
    missing=""
    for size in "${sizes[@]}"; do
      found=0
      for dir in ${dirs}; do
        if [[ -d "${dir}/decoded" ]] && find "${dir}/decoded" -maxdepth 1 -type f -size "${size}c" | grep -q .; then
          found=1
          break
        fi
      done
      (( found )) || missing+=" ${size}"
    done
    [[ -z "${missing}" ]] && return 0
    if (( $(acc_now_ms) >= deadline )); then
      acc_fail "the node's decoded store holds no image of${missing} bytes after ${secs} s"
      return 1
    fi
    sleep 1
  done
}

# ----------------------------------------------------------------------------------------------
# Tools drives

# acc_tools_release <bin> <origin config> <store url> <token file> <name>: stores the staged drive
# (ACC_TOOLS) and its attestation in the durable origin through agentrun-remote-image publish-tools
# (with each kernel of ACC_TOOLS_KERNELS, "<backend>:<arch>:<file>"), stages the printed body as
# the tools release <name> on the store and activates it.
acc_tools_release() {
  local bin="${1%/}" origin="$2" store="${3%/}" token="$4" name="$5" body code kernel
  [[ -n "${ACC_TOOLS:-}" ]] || acc_die "acc_tools_release runs after acc_stage_tools"
  local -a args=(publish-tools --origin "${origin}" --image "${ACC_TOOLS}")
  for kernel in ${ACC_TOOLS_KERNELS:-}; do
    args+=(--kernel "${kernel}")
  done
  body="$("${bin}/agentrun-remote-image" "${args[@]}" 2> "${ACC_REPORT_DIR:-/tmp}/tools-release-${name}.log")" \
    || acc_die "the tools release ${name} could not be stored: $(tail -n 2 "${ACC_REPORT_DIR:-/tmp}/tools-release-${name}.log" | tr '\n' ' ')"
  code="$(acc_http PUT "${store}/internal/v1/tools-releases/${name}" "${token}" "${body}")"
  [[ "${code}" == 200 ]] || acc_die "staging the tools release ${name} answered ${code}"
  code="$(acc_http POST "${store}/internal/v1/tools-releases/${name}:activate" "${token}")"
  [[ "${code}" == 200 ]] || acc_die "activating the tools release ${name} answered ${code}"
  acc_note "the tools release ${name} holds $(basename "${ACC_TOOLS}") and is active"
}

# ----------------------------------------------------------------------------------------------
# The store, the link and the guest network profile

# acc_register_tenant <store url> <token file> <name>: registers a tenant's name with the store and
# prints its ID. A name registered before answers the same ID, so a drill learns the ID rather
# than storing it.
acc_register_tenant() {
  local store="${1%/}" token="$2" name="$3" out code
  out="$(mktemp)"
  code="$(acc_http POST "${store}/internal/v1/tenants" "${token}" "{\"name\": \"${name}\"}" "${out}")"
  if [[ "${code}" != 200 && "${code}" != 201 ]]; then
    echo "registering the tenant ${name} answered ${code}: $(head -c 300 "${out}")" >&2
    rm -f -- "${out:?}"
    return 1
  fi
  acc_json "${out}" tenant_id
  rm -f -- "${out:?}"
}

# acc_s3_bucket <endpoint> <bucket> <access key> <secret key> [region]: creates a bucket with a
# hand-signed (SigV4) request, so no client needs installing, trying for a minute while the store
# starts. A bucket already there is not an error.
acc_s3_bucket() {
  python3 -I -c '
import datetime, hashlib, hmac, sys, time, urllib.error, urllib.parse, urllib.request
endpoint, bucket, access, secret = sys.argv[1:5]
region = sys.argv[5] if len(sys.argv) > 5 else "us-east-1"
url = endpoint.rstrip("/") + "/" + bucket
host = urllib.parse.urlparse(url).netloc
def sign(key, text):
    return hmac.new(key, text.encode(), hashlib.sha256).digest()
last = "no answer"
for attempt in range(60):
    now = datetime.datetime.now(datetime.timezone.utc)
    stamp, day = now.strftime("%Y%m%dT%H%M%SZ"), now.strftime("%Y%m%d")
    payload = hashlib.sha256(b"").hexdigest()
    headers = {"host": host, "x-amz-content-sha256": payload, "x-amz-date": stamp}
    names = ";".join(sorted(headers))
    canonical = "\n".join(["PUT", "/" + bucket, "", "".join(f"{k}:{headers[k]}\n" for k in sorted(headers)), names, payload])
    scope = f"{day}/{region}/s3/aws4_request"
    text = "\n".join(["AWS4-HMAC-SHA256", stamp, scope, hashlib.sha256(canonical.encode()).hexdigest()])
    key = sign(sign(sign(sign(("AWS4" + secret).encode(), day), region), "s3"), "aws4_request")
    signature = hmac.new(key, text.encode(), hashlib.sha256).hexdigest()
    request = urllib.request.Request(url, method="PUT", headers={
        "x-amz-content-sha256": payload, "x-amz-date": stamp,
        "Authorization": f"AWS4-HMAC-SHA256 Credential={access}/{scope}, SignedHeaders={names}, Signature={signature}"})
    try:
        with urllib.request.urlopen(request, timeout=5):
            sys.exit(0)
    except urllib.error.HTTPError as error:
        if error.code == 409:
            sys.exit(0)
        last = f"{error.code} {error.read()[:200]!r}"
    except Exception as error:
        last = str(error)
    time.sleep(1)
sys.stderr.write(f"the bucket {bucket} could not be made at {endpoint}: {last}\n")
sys.exit(1)
' "$@"
}

# acc_netem_limit <rtt-ms>: the netem queue a shaped link needs: what 12 Gbit/s puts in flight in
# one round trip (in 1,500-byte packets), and netem's own 1,000 at least. A shorter queue would
# cap the link's rate on its own, beside the delay.
acc_netem_limit() {
  awk -v rtt="${1:-0}" 'BEGIN {
    packets = 12e9 * rtt / 1000 / (1500 * 8)
    whole = int(packets); if (whole < packets) whole++
    if (whole < 1000) whole = 1000
    printf "%d\n", whole
  }'
}

# acc_native_profile: the guest network profile a drill runs and the adapter profile version that
# names it, "<profile> <version>": dual-stack, the deployment's default, unless
# AGENTRUN_NATIVE_PROFILE says otherwise. Every profile is delivered under adapter profile 1, the
# one version this tree's API server and nodes speak.
acc_native_profile() {
  local profile="${AGENTRUN_NATIVE_PROFILE:-dual-stack}"
  case "${profile}" in
    dual-stack | ipv4-only | ipv6-only) ;;
    *) echo "AGENTRUN_NATIVE_PROFILE is ${profile}: a guest profile is dual-stack, ipv4-only or ipv6-only" >&2; return 2 ;;
  esac
  printf '%s %s\n' "${profile}" "${ACC_ADAPTER_PROFILE_VERSION:-1}"
}

# acc_api_network <api-server config>: gives an API server's file the adapter profile version its
# nodes deliver. The API server's file names none: every create it makes asks profile 1, so a
# profile of another version is a step this tree cannot take.
acc_api_network() {
  local config="$1" version
  acc_require_file "the API server's file" "${config}"
  version="$(acc_native_profile | cut -d' ' -f2)" || return 1
  if [[ "${version}" != 1 ]]; then
    acc_unported "the API server asks adapter profile ${version}" \
      "the API server's file names no adapter profile version: every create it makes asks profile 1"
    return 1
  fi
  return 0
}

# ----------------------------------------------------------------------------------------------
# Planes: how several drills share one host. A host has ACC_PLANES (ten) native planes, 0 to 9. A
# plane fixes a node's addresses, its transit pools, its listener ports and its account:
#
#   v4 transit pool   10.(240+i).0.0/16          (plane 0 keeps the node's default pools)
#   v6 transit pool   fd42:7362:6e61::/48 (plane 0) or fd42:7362:6e7<i>::/48
#   marks             prefix 0x80000000 | (i << 26) under the mask 0xfc000000
#   network account   uid 64980 + i (or the plane's sysusers account, unit-run)
#   ports             the drill's own port + 1000 x slot
#   node id           "<id>" at slot 0, else "<id>-s<slot>"
#
# Planes are claimed with flock: claim.lock (one claim at a time on the host) and plane-<i>.lock
# per plane, under ACC_SLOT_DIR.

_acc_plane_v4() { printf '10.%d.0.0/16\n' "$(( 240 + $1 ))"; }

_acc_plane_v6() {
  if (( $1 == 0 )); then
    printf 'fd42:7362:6e61::/48\n'
  else
    printf 'fd42:7362:6e7%d::/48\n' "$1"
  fi
}

_acc_plane_prefix() { printf '%d\n' "$(( 0x80000000 | ($1 << 26) ))"; }

# acc_plane_holder <index>: what holds a plane, whether or not it took a lock here, a line a
# holder; status 1 when nothing does. It reads every ar_marks_* claim table's comment
# (v1:<node>:<prefix>:<mask>:<uid>) and matches the claim's range against the plane's under both
# masks, or its uid against the plane's uid or the plane's sysusers account; then looks for routes
# into the plane's v4 /16 and v6 /48. A claim that does not read is itself a holder: an unreadable
# claim is never assumed free.
acc_plane_holder() {
  local index="$1" account_uid
  account_uid="$(id -u "$(_acc_plane_account "${index}")" 2>/dev/null || true)"
  python3 -I -c '
import ipaddress, json, subprocess, sys
prefix, mask, uid, account, v4, v6 = int(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3]), sys.argv[4], sys.argv[5], sys.argv[6]
held = []
def run(*command):
    try:
        out = subprocess.run(command, capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return out.stdout if out.returncode == 0 else None
tables = run("nft", "-j", "list", "tables")
if tables:
    for entry in json.loads(tables).get("nftables", []):
        table = entry.get("table")
        if not table or not table.get("name", "").startswith("ar_marks_"):
            continue
        name, comment = table["name"], table.get("comment")
        fields = (comment or "").split(":")
        if len(fields) != 5 or fields[0] != "v1" or not all(f.isdigit() for f in fields[2:]):
            held.append(f"{name}, whose claim does not read")
            continue
        claim_prefix, claim_mask, claim_uid = int(fields[2]), int(fields[3]), int(fields[4])
        if (claim_prefix ^ prefix) & (claim_mask & mask) == 0:
            held.append(f"{name}, whose marks overlap the plane")
        elif claim_uid == uid or (account and claim_uid == int(account)):
            held.append(f"{name}, whose network account is the plane uid {claim_uid}")
for family, network in (("-4", v4), ("-6", v6)):
    out = run("ip", "-j", family, "route", "show", "table", "all")
    if not out:
        continue
    plane = ipaddress.ip_network(network)
    for route in json.loads(out):
        dst = route.get("dst", "")
        if not dst or dst == "default" or route.get("type") in ("local", "broadcast", "multicast"):
            continue
        try:
            target = ipaddress.ip_network(dst, strict=False)
        except ValueError:
            continue
        if target.version == plane.version and target.prefixlen > 0 and target.overlaps(plane):
            device = route.get("dev", "?")
            held.append(f"a route to {dst} via {device}")
print("\n".join(held))
sys.exit(0 if held else 1)
' "$(_acc_plane_prefix "${index}")" "${ACC_PLANE_MARK_MASK}" "$(( ACC_PLANE_UID_BASE + index ))" \
    "${account_uid}" "$(_acc_plane_v4 "${index}")" "$(_acc_plane_v6 "${index}")"
}

# acc_slot_claiming [secs]: takes claim.lock: one claim at a time on the host, because a claim
# takes planes one by one and two made at once would each see the other's half-taken run and
# both pass over planes neither ends up holding.
acc_slot_claiming() {
  local secs="${1:-${ACC_SLOT_WAIT:-600}}"
  mkdir -p "${ACC_SLOT_DIR}" || acc_die "cannot make ${ACC_SLOT_DIR}"
  exec {ACC_CLAIM_FD}>>"${ACC_SLOT_DIR}/claim.lock" || acc_die "cannot open ${ACC_SLOT_DIR}/claim.lock"
  if ! flock -w "${secs}" "${ACC_CLAIM_FD}"; then
    exec {ACC_CLAIM_FD}>&-
    ACC_CLAIM_FD=""
    return 1
  fi
}

_acc_slot_claimed() {
  if [[ -n "${ACC_CLAIM_FD:-}" ]]; then
    exec {ACC_CLAIM_FD}>&-
    ACC_CLAIM_FD=""
  fi
}

# acc_slot_take <first> <count>: takes plane-<i>.lock with flock -n and asks acc_plane_holder for
# each plane of the run, all or nothing: on a refusal every descriptor taken is released and the
# reason left in ACC_SLOT_REFUSED.
acc_slot_take() {
  local first="$1" count="$2" index fd holder
  local -a taken=()
  ACC_SLOT_REFUSED=""
  if (( first < 0 || count < 1 || first + count > ACC_PLANES )); then
    ACC_SLOT_REFUSED="planes ${first} to $(( first + count - 1 )) are not all among the host's ${ACC_PLANES}"
    return 1
  fi
  for (( index = first; index < first + count; index++ )); do
    if ! exec {fd}>>"${ACC_SLOT_DIR}/plane-${index}.lock"; then
      ACC_SLOT_REFUSED="cannot open plane-${index}.lock"
      break
    fi
    if ! flock -n "${fd}"; then
      exec {fd}>&-
      ACC_SLOT_REFUSED="plane ${index} is claimed by another run"
      break
    fi
    taken+=("${fd}")
    if holder="$(acc_plane_holder "${index}")"; then
      ACC_SLOT_REFUSED="plane ${index} is held: ${holder//$'\n'/; }"
      break
    fi
  done
  if [[ -n "${ACC_SLOT_REFUSED}" ]]; then
    for fd in ${taken[@]+"${taken[@]}"}; do
      exec {fd}>&-
    done
    return 1
  fi
  ACC_SLOT_FDS+=("${taken[@]}")
}

# acc_slot_claim <nodes>: holds a run of <nodes> consecutive free planes: ACC_SLOT's, or the first
# free run with ACC_SLOT=auto, waiting up to ACC_SLOT_WAIT (600 s), so a drill started while others
# hold the host waits for one to end rather than failing. Sets and exports ACC_SLOT,
# ACC_SLOT_HELD and ACC_SLOT_COUNT. A drill started by one that holds its planes (ACC_SLOT_HELD=1
# in its environment) uses them.
acc_slot_claim() {
  local nodes="${1:-1}" want="${ACC_SLOT:-0}" wait="${ACC_SLOT_WAIT:-600}" deadline first found="" left
  [[ "${nodes}" =~ ^[1-9][0-9]*$ ]] || acc_die "acc_slot_claim takes a number of nodes, not ${nodes}"
  if [[ "${ACC_SLOT_HELD:-0}" == 1 && "${want}" =~ ^[0-9]+$ ]] && (( ${ACC_SLOT_COUNT:-0} >= nodes )); then
    acc_note "native planes ${want} to $(( want + nodes - 1 )) are held by the run that started this one"
    export ACC_SLOT ACC_SLOT_HELD ACC_SLOT_COUNT
    return 0
  fi
  [[ "${want}" == auto || "${want}" =~ ^[0-9]+$ ]] || acc_die "ACC_SLOT is 0 to $(( ACC_PLANES - 1 )) or auto, not ${want}"
  (( nodes <= ACC_PLANES )) || acc_die "${nodes} planes asked of a host of ${ACC_PLANES}"
  deadline=$(( SECONDS + wait ))
  while :; do
    left=$(( deadline - SECONDS ))
    (( left > 0 )) || left=0
    if acc_slot_claiming "${left}"; then
      if [[ "${want}" == auto ]]; then
        local refusals=""
        for (( first = 0; first + nodes <= ACC_PLANES; first++ )); do
          if acc_slot_take "${first}" "${nodes}"; then
            found="${first}"
            break
          fi
          refusals+="${refusals:+; }${ACC_SLOT_REFUSED}"
        done
        ACC_SLOT_REFUSED="${refusals}"
      elif acc_slot_take "${want}" "${nodes}"; then
        found="${want}"
      fi
      _acc_slot_claimed
    fi
    if [[ -n "${found}" ]]; then
      ACC_SLOT="${found}"
      ACC_SLOT_HELD=1
      ACC_SLOT_COUNT="${nodes}"
      export ACC_SLOT ACC_SLOT_HELD ACC_SLOT_COUNT
      acc_note "claimed native plane(s) ${ACC_SLOT} to $(( ACC_SLOT + nodes - 1 ))"
      return 0
    fi
    if (( SECONDS >= deadline )); then
      acc_die "no run of ${nodes} free native plane(s) within ${wait} s: ${ACC_SLOT_REFUSED:-claim.lock was held throughout}"
    fi
    sleep 5
  done
}

# acc_slot_hold <name>: holds one more thing a host has one of (a port such as 443, say) for the
# drill's life, waiting up to ACC_SLOT_WAIT for it.
acc_slot_hold() {
  local name="$1" fd
  [[ "${name}" =~ ^[A-Za-z0-9._-]+$ ]] || acc_die "acc_slot_hold takes a plain name, not ${name}"
  mkdir -p "${ACC_SLOT_DIR}" || acc_die "cannot make ${ACC_SLOT_DIR}"
  exec {fd}>>"${ACC_SLOT_DIR}/hold-${name}.lock" || acc_die "cannot open hold-${name}.lock"
  flock -w "${ACC_SLOT_WAIT:-600}" "${fd}" || acc_die "${name} stayed held by another run for ${ACC_SLOT_WAIT:-600} s"
  ACC_SLOT_FDS+=("${fd}")
}

# acc_slot_port <base>: the drill's port moved by 1,000 a slot.
acc_slot_port() {
  [[ "${ACC_SLOT:-}" =~ ^[0-9]+$ ]] || acc_die "acc_slot_port runs after acc_slot_claim"
  printf '%d\n' "$(( $1 + 1000 * ACC_SLOT ))"
}

# acc_slot_node_id <id>: the node id a drill's node takes in this slot: <id> at slot 0, else
# <id>-s<slot>. A node id is [a-z0-9-], never an underscore.
acc_slot_node_id() {
  local id="$1"
  [[ "${id}" =~ ^[a-z0-9]([a-z0-9-]*[a-z0-9])?$ ]] || acc_die "a node id is lowercase letters, digits and dashes, not ${id}"
  [[ "${ACC_SLOT:-}" =~ ^[0-9]+$ ]] || acc_die "acc_slot_node_id runs after acc_slot_claim"
  if (( ACC_SLOT == 0 )); then
    printf '%s\n' "${id}"
  else
    printf '%s-s%d\n' "${id}" "${ACC_SLOT}"
  fi
}

# acc_slot_names_free <node id>...: stops the run where the host already holds ar_policy_<id> or
# ar_marks_<id> that is not this drill's (ACC_OWN_NODE_IDS: the ids this run has configured, so
# a node it configures again finds its own tables from its last start).
acc_slot_names_free() {
  local id table
  command -v nft >/dev/null 2>&1 || return 0
  for id in "$@"; do
    case " ${ACC_OWN_NODE_IDS} " in *" ${id} "*) continue ;; esac
    for table in "ar_policy_${id}" "ar_marks_${id}"; do
      if _acc_nft_has_table inet "${table}"; then
        acc_die "the host already holds inet ${table}, which is not this drill's: another node ${id} keeps it; remove it by that node's names or take another slot"
      fi
    done
  done
}

# acc_slot_node <config> <id>: names the node of a config for this slot (acc_slot_node_id), after
# checking the host holds no other node's tables of that name, and remembers it as this run's.
acc_slot_node() {
  local config="$1" id
  id="$(acc_slot_node_id "$2")" || exit 1
  acc_slot_names_free "${id}"
  acc_toml_set "${config}" node node_id "\"${id}\""
  case " ${ACC_OWN_NODE_IDS} " in
    *" ${id} "*) ;;
    *) ACC_OWN_NODE_IDS="${ACC_OWN_NODE_IDS:+${ACC_OWN_NODE_IDS} }${id}" ;;
  esac
  ACC_NODE_ID="${id}"
  export ACC_OWN_NODE_IDS
}

# acc_pool_stock <config>: what a node keeps ready for the starts to come, by ACC_POOL_STOCK:
# "<slots>,<devices>", with as many VMM processes as slots (8,64 where it is unset), or `shipped`
# for the depths of the node's own file. Those are made for a node alone on a large host: over two
# thousand idle VMM processes, which a drill of a few sandboxes has no use for and a small host no
# room. A number measured with one stock is not compared with one measured with another.
acc_pool_stock() {
  local config="$1" stock="${ACC_POOL_STOCK:-8,64}" slots devices key depth
  [[ "${stock}" == shipped ]] && return 0
  [[ "${stock}" =~ ^([0-9]+),([0-9]+)$ ]] \
    || acc_die "ACC_POOL_STOCK is <slots>,<devices> or shipped, not ${stock}"
  slots="${BASH_REMATCH[1]}"
  devices="${BASH_REMATCH[2]}"
  acc_toml_set "${config}" pool.slot low_watermark "${slots}"
  acc_toml_set "${config}" pool.slot high_watermark "${slots}"
  acc_toml_set "${config}" pool.ublk high_watermark "${devices}"
  acc_toml_set "${config}" pool.ublk.disk low_watermark "$(( devices / 2 ))"
  acc_toml_set "${config}" pool.ublk.disk started_high_watermark "$(( devices / 2 ))"
  # A drill counts the host's devices once its guests are gone.
  acc_toml_set "${config}" pool.ublk.disk started_idle_secs 0
  acc_toml_set "${config}" pool.ublk.memory low_watermark "$(( devices / 2 ))"
  # A smaller depth the drill chose (none, to count its VMMs) stays.
  for key in low_watermark high_watermark ready_leaves; do
    depth="$(acc_toml_get "${config}" pool.process "${key}" "")"
    [[ "${depth}" =~ ^[0-9]+$ ]] && (( depth <= slots )) && continue
    acc_toml_set "${config}" pool.process "${key}" "${slots}"
  done
}

# acc_native_plane <config> [index]: gives a node its plane, the claim's first plane plus index:
# its policy directory and guest profile, its network account, its marks, its transit pools (a
# plane above 0), its metrics ports (19300 + 10 x plane for the remote process, the next for
# the network process) and, where the file still names a deployment's address, its peer endpoint
# on loopback (the port after those). Dies unless acc_slot_claim ran first: a node takes a native
# plane only through a claim. Also gives the node a drill's stocks (acc_pool_stock), and applies
# what the environment asks of every node: ACC_NODE_LANDLOCK and ACC_CAPTURE_WRITES. A VMM always
# runs under its Landlock ruleset, so a run that asks for another choice dies.
acc_native_plane() {
  local config="$1" index="${2:-0}" plane prefix uid profile peer
  [[ "${ACC_SLOT_HELD:-0}" == 1 && "${ACC_SLOT:-}" =~ ^[0-9]+$ ]] \
    || acc_die "acc_native_plane before acc_slot_claim: a node takes a native plane only through a claim"
  [[ "${index}" =~ ^[0-9]+$ ]] && (( index < ${ACC_SLOT_COUNT:-1} )) \
    || acc_die "plane index ${index} is outside this run's claim of ${ACC_SLOT_COUNT:-1}"
  plane=$(( ACC_SLOT + index ))
  prefix="$(_acc_plane_prefix "${plane}")"
  uid="$(_acc_plane_account_uid "${plane}")" || exit 1
  profile="$(acc_native_profile)" || exit 1
  mkdir -p "$(dirname "$(realpath -m "${config}")")/egress-policies"
  acc_toml_set "${config}" network.native policy_directory "\"$(dirname "$(realpath -m "${config}")")/egress-policies\""
  acc_toml_set "${config}" network.native guest_profile "\"${profile%% *}\""
  acc_toml_set "${config}" network.native net_uid "${uid}"
  acc_toml_set "${config}" network.native control_uid 0
  acc_toml_set "${config}" network.native marks "\"$(printf '0x%08x-0x%08x' "${prefix}" "$(( prefix | 0x03ffffff ))")\""
  if (( plane > 0 )); then
    acc_toml_set "${config}" network.native ipv4_cidr "\"$(_acc_plane_v4 "${plane}")\""
    acc_toml_set "${config}" network.native ipv6_cidr "\"$(_acc_plane_v6 "${plane}")\""
  fi
  if [[ "$(_acc_toml count "${config}" remote)" == 0 ]]; then
    _acc_toml append "${config}" "[remote]" || acc_die "cannot add [remote] to ${config}"
  fi
  acc_toml_set "${config}" remote metrics_listen "\"127.0.0.1:$(( 19300 + 10 * plane ))\""
  acc_toml_set "${config}" network metrics_listen "\"127.0.0.1:$(( 19301 + 10 * plane ))\""
  peer="$(_acc_toml get "${config}" remote_block.range_provider bind_addr "")"
  if [[ -n "${peer}" && "${peer}" != 127.0.0.1:* ]]; then
    acc_toml_set "${config}" remote_block.range_provider bind_addr \
      "\"127.0.0.1:$(( 19302 + 10 * plane ))\""
  fi
  acc_pool_stock "${config}"
  [[ -n "${ACC_NODE_LANDLOCK:-}" ]] && acc_toml_set "${config}" node landlock "\"${ACC_NODE_LANDLOCK}\""
  [[ -n "${ACC_CAPTURE_WRITES:-}" ]] && acc_toml_set "${config}" vmm capture_writes "\"${ACC_CAPTURE_WRITES}\""
  [[ -z "${ACC_VMM_LANDLOCK:-}" || "${ACC_VMM_LANDLOCK}" == required ]] \
    || acc_die "ACC_VMM_LANDLOCK=${ACC_VMM_LANDLOCK}: every VMM runs under its Landlock ruleset, and no setting changes that"
  ACC_LAST_PLANE_CONFIG="${config}"
  ACC_LAST_PLANE_INDEX="${index}"
  _acc_add_config "${config}"
}

# ----------------------------------------------------------------------------------------------
# Was the host ours?

# acc_host_others: what else is running nodes on this host, a line a thing: an agentrund
# process naming none of this run's configs (found by its executable's name and its arguments'
# form), a native plane outside this run's claim that something holds, a claim table of a node
# this run did not configure. It sees only nodes of its own kind.
acc_host_others() {
  local proc pid exe index holder first=-1 count=0 table
  local -a args
  for proc in /proc/[0-9]*; do
    pid="${proc#/proc/}"
    exe="$(readlink "${proc}/exe" 2>/dev/null)" || continue
    exe="${exe% (deleted)}"
    [[ "$(basename "${exe}")" == agentrund ]] || continue
    [[ "$(_acc_proc_state "${pid}")" != Z ]] || continue
    mapfile -t args < <(_acc_proc_args "${pid}")
    local config="" settings="" previous="" word
    for word in "${args[@]:1}"; do
      [[ "${previous}" == --config ]] && config="${word}"
      [[ "${previous}" == --settings ]] && settings="${word}"
      previous="${word}"
    done
    if [[ -n "${config}" ]]; then
      [[ "${config}" == /* ]] || config="$(readlink "${proc}/cwd" 2>/dev/null)/${config}"
      case " ${ACC_OWN_CONFIGS} " in *" $(realpath -m "${config}") "*) continue ;; esac
      printf 'agentrund %s (%s) of %s\n' "${pid}" "${args[1]:-control}" "${config}"
    elif [[ -n "${settings}" ]]; then
      [[ -n "${ACC_SCRATCH_MOUNT:-}" && "${settings}" == "${ACC_SCRATCH_MOUNT}/"* ]] && continue
      printf 'an egress worker %s of %s\n' "${pid}" "${settings}"
    fi
  done
  if [[ "${ACC_SLOT_HELD:-0}" == 1 && "${ACC_SLOT:-}" =~ ^[0-9]+$ ]]; then
    first="${ACC_SLOT}"
    count="${ACC_SLOT_COUNT:-1}"
  fi
  for (( index = 0; index < ACC_PLANES; index++ )); do
    (( index >= first && index < first + count )) && continue
    if holder="$(acc_plane_holder "${index}")"; then
      printf 'plane %d: %s\n' "${index}" "${holder//$'\n'/; }"
    fi
  done
  if command -v nft >/dev/null 2>&1; then
    while read -r table; do
      case " ${ACC_OWN_NODE_IDS} " in *" ${table#ar_marks_} "*) continue ;; esac
      printf 'the node %s holds its claim table %s\n' "${table#ar_marks_}" "${table}"
    done < <(nft -j list tables 2>/dev/null | python3 -I -c '
import json, sys
try:
    document = json.load(sys.stdin)
except ValueError:
    sys.exit(0)
for entry in document.get("nftables", []):
    table = entry.get("table")
    if table and table.get("name", "").startswith("ar_marks_"):
        print(table["name"])
')
  fi
  return 0
}

# acc_alone <when>: whether the run had the host to itself ("at start", "at end"). A run that
# measures latency, throughput or memory is only as good as this answer; it notes
# "WARN not alone on this host <when>" with what else ran, and answers status 1.
acc_alone() {
  local when="$1" others
  others="$(acc_host_others)"
  if [[ -z "${others}" ]]; then
    acc_note "alone on this host ${when}"
    return 0
  fi
  acc_note "WARN not alone on this host ${when}: ${others//$'\n'/; }"
  return 1
}
