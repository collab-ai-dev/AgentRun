#!/usr/bin/env bash
# Takes the symbols off release programs and keeps them in a file beside each.
#
# The release profile strips the symbols, and a debugger finds a function by nothing else: the
# scenarios that stop a node at a step of its work need them. Linked with their symbols and split
# here, a program has the code, the data and the build ID that it ships with, and PROGRAM.debug
# names its functions. A debugger finds that file by itself.
#
#   CARGO_PROFILE_RELEASE_STRIP=none cargo build --release -p agentrun-daemon
#   scripts/keep-symbols.sh target/release/agentrund
set -euo pipefail
export LC_ALL=C

[[ $# -gt 0 ]] || { echo "usage: scripts/keep-symbols.sh PROGRAM..." >&2; exit 2; }
for tool in objcopy readelf; do
  command -v "${tool}" > /dev/null || { echo "no ${tool} on this host" >&2; exit 2; }
done

build_id() { readelf -n "$1" 2> /dev/null | awk '/Build ID:/ { print $3; exit }'; }

for program in "$@"; do
  [[ -f "${program}" ]] || { echo "${program} is no file" >&2; exit 2; }
  kept="${program}.debug"
  id="$(build_id "${program}")"
  [[ -n "${id}" ]] || { echo "${program} has no build ID: its symbols could not be told from another build's" >&2; exit 1; }
  if [[ "$(readelf -S -W "${program}")" != *" .symtab "* ]]; then
    # A second run finds the program split already.
    [[ -f "${kept}" && "$(build_id "${kept}")" == "${id}" ]] && continue
    echo "${program} has no symbols: build it with CARGO_PROFILE_RELEASE_STRIP=none" >&2
    exit 1
  fi
  objcopy --only-keep-debug "${program}" "${kept}.new"
  chmod a-x "${kept}.new"
  mv -f "${kept}.new" "${kept}"
  # Written anew and renamed: the build keeps a hard link of the program it linked.
  (cd "$(dirname "${kept}")" && objcopy --strip-all --add-gnu-debuglink="$(basename "${kept}")" \
    "$(basename "${program}")" "$(basename "${program}").new")
  chmod --reference="${program}" "${program}.new"
  mv -f "${program}.new" "${program}"
  [[ "$(build_id "${program}")" == "${id}" && "$(build_id "${kept}")" == "${id}" ]] \
    || { echo "${program}: the build ID did not survive the split" >&2; exit 1; }
  echo "${program}: $(stat -c %s "${program}") bytes, its symbols $(stat -c %s "${kept}") bytes in ${kept}"
done
