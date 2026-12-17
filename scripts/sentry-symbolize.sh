#!/usr/bin/env bash
# Expand a sentry dump or log against the full build: under each frame, its source line and the
# chain of functions inlined at it, read from the .debug file of the same build.
#
# TEXT is a dump (agentrun-sentry --dump, agentrun-sentry-oci debug --stacks, the agent's
# diagnostics), whose header is `sentry <pid> binary <path> build-id <hex> base ...` and whose frames
# are `frame +0x...` and `scan +0x...` lines; or the sentry's JSON log, whose start record carries
# "build_id", whose records may hold "frames":"0x..,0x.." and whose fault record holds "offset".
# FILE is the build's full file: bin/agentrun-sentry.debug of a regression run, or any build of
# the release-sentry profile that was not stripped. The line tables are read with gdb, because
# addr2line answers `?` for every line of the sentry's one LTO unit.
#
# Prints the annotated text on stdout. A failure prints `FAIL ...` on stderr and exits 1; bad usage
# exits 2. Needs gdb, readelf and python3.
set -euo pipefail
export LC_ALL=C

usage() {
  echo "usage: sentry-symbolize.sh TEXT FILE" >&2
  echo "  TEXT  a sentry dump or the sentry's JSON log" >&2
  echo "  FILE  the full (.debug) file of the build that TEXT names" >&2
  exit "${1:-2}"
}
[[ ${1:-} == -h || ${1:-} == --help ]] && usage 0
[[ $# -eq 2 ]] || usage
TEXT=$1 FILE=$2
die() { echo "FAIL $*" >&2; exit 1; }
[[ -f $TEXT ]] || die "no text $TEXT"
[[ -f $FILE ]] || die "no file $FILE"
for tool in gdb readelf python3; do command -v "$tool" > /dev/null || die "$tool is not on PATH"; done

WORK=$(mktemp -d "${TMPDIR:-/tmp}/sentry-symbolize.XXXXXX")
trap 'rm -rf "$WORK"' EXIT

# The build the text names: exactly one.
ids=$(python3 - "$TEXT" << 'PY'
import re, sys
ids = set()
with open(sys.argv[1], encoding="utf-8", errors="replace") as f:
    for line in f:
        m = re.match(r"^sentry \d+ binary .* build-id ([0-9a-f]+) base", line)
        if m:
            ids.add(m.group(1))
        if re.search(r'"event"\s*:\s*"start"', line):
            m = re.search(r'"build_id"\s*:\s*"([0-9a-f]+)"', line)
            if m:
                ids.add(m.group(1))
print(" ".join(sorted(ids)))
PY
)
set -- $ids
[[ $# -ne 0 ]] || die "$TEXT names no build: no dump header and no start record with a build_id"
[[ $# -eq 1 ]] || die "$TEXT names $# builds: $ids"
want=$1
have=$(readelf --notes "$FILE" 2> /dev/null | awk '/Build ID:/ { print $3; exit }')
[[ -n $have ]] || die "$FILE has no build ID"
[[ $have == "$want" ]] || die "$FILE is the build $have, and the dump the build $want"
readelf -S --wide "$FILE" 2> /dev/null | grep -q '\.debug_line' ||
  die "$FILE has no .debug_line: a shipped copy, not the full file"

# Pass 1: each offset once, with its kind. A frame is a return address (`ret`), whose call is the
# byte before it; a fault's offset is the faulting instruction (`pc`). An offset is from the
# image's first mapping, so the file's address adds the virtual address of its first segment.
python3 - "$TEXT" "$FILE" > "$WORK/offsets" << 'PY'
import re, struct, sys
with open(sys.argv[2], "rb") as f:
    head = f.read(64)
    phoff, = struct.unpack_from("<Q", head, 32)
    phentsize, phnum = struct.unpack_from("<HH", head, 54)
    first = None
    for i in range(phnum):
        f.seek(phoff + i * phentsize)
        p_type, _, p_offset, p_vaddr = struct.unpack("<IIQQ", f.read(24))
        if p_type == 1 and (first is None or p_offset == 0):
            first = p_vaddr - p_offset
            if p_offset == 0:
                break
first = first or 0
seen = {}
with open(sys.argv[1], encoding="utf-8", errors="replace") as f:
    for line in f:
        m = re.match(r"^\s*(?:frame|scan) \+0x([0-9a-f]+)", line)
        if m:
            seen.setdefault(int(m.group(1), 16), "ret")
        m = re.search(r'"frames"\s*:\s*"([0-9a-fx,]*)"', line)
        if m:
            for word in m.group(1).split(","):
                if word.startswith("0x"):
                    seen.setdefault(int(word, 16), "ret")
        m = re.search(r'"event"\s*:\s*"fault"', line) and re.search(r'"offset"\s*:\s*(\d+)', line)
        if m:
            seen[int(m.group(1))] = "pc"
for offset, kind in sorted(seen.items()):
    print(offset, kind, offset + first)
PY

# gdb reads the line tables and the inlined chains.
cat > "$WORK/expand.py" << 'PY'
import json
import os
import re

import gdb

gdb.execute("set pagination off")
SHORT = re.compile(r"(crates/|library/|index\.crates\.io-[0-9a-f]+/)")


def shorten(path):
    m = SHORT.search(path)
    return path[m.start():] if m else path


with open(os.environ["SYMBOLIZE_IN"]) as src, open(os.environ["SYMBOLIZE_OUT"], "w") as out:
    for line in src:
        offset, kind, address = line.split()
        pc = int(address) - 1 if kind == "ret" else int(address)
        names = []
        try:
            block = gdb.block_for_pc(pc)
        except RuntimeError:
            block = None
        while block is not None:
            if block.function is not None and (not names or names[-1] != block.function.print_name):
                names.append(block.function.print_name)
            block = block.superblock
        sal = gdb.find_pc_line(pc)
        where = f"{shorten(sal.symtab.filename)}:{sal.line}" if sal.symtab is not None else "?"
        out.write(json.dumps({"offset": int(offset), "at": where, "in": names}) + "\n")
PY
SYMBOLIZE_IN=$WORK/offsets SYMBOLIZE_OUT=$WORK/expanded gdb -batch -nx -x "$WORK/expand.py" "$FILE" > "$WORK/gdb.log" 2>&1 ||
  { sed 's/^/  /' "$WORK/gdb.log" >&2; die "gdb could not read $FILE"; }

# Pass 2: the text again, each frame followed by its expansion.
python3 - "$TEXT" "$WORK/expanded" << 'PY'
import json, re, sys
expanded = {}
with open(sys.argv[2]) as f:
    for line in f:
        e = json.loads(line)
        expanded[e["offset"]] = e


def expand(offset, indent):
    e = expanded.get(offset)
    if e is None:
        return
    print(f"{indent}at {e['at']}")
    for i, name in enumerate(e["in"]):
        print(f"{indent}{'in' if i == 0 else 'inlined in'} {name}")


with open(sys.argv[1], encoding="utf-8", errors="replace") as f:
    for line in f:
        line = line.rstrip("\n")
        print(line)
        m = re.match(r"^(\s*)(?:frame|scan) \+0x([0-9a-f]+)", line)
        if m:
            expand(int(m.group(2), 16), m.group(1) + "    ")
            continue
        fault = re.search(r'"event"\s*:\s*"fault"', line) and re.search(r'"offset"\s*:\s*(\d+)', line)
        if fault:
            print(f"  fault +{int(fault.group(1)):#x}")
            expand(int(fault.group(1)), "      ")
        frames = re.search(r'"frames"\s*:\s*"([0-9a-fx,]*)"', line)
        if frames:
            for word in frames.group(1).split(","):
                if word.startswith("0x"):
                    print(f"  frame +{word}")
                    expand(int(word, 16), "      ")
PY
