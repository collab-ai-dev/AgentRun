#!/usr/bin/env bash
# The files CPython's tests would download at run time, each checked against its SHA-256 in
# python-test-data.tsv, written into a directory (for the Python image's build) or into an image
# that already exists (with debugfs, each file read back).
#
# Each file comes from the cache when its digest matches, else from the tests' data repository at
# its pinned commit, else through each mirror prefix put before that URL, else from the site
# itself. A file whose digest differs is refused, wherever it came from. The files written into an
# image are root's (owner and group 0), so writing into an image needs root.
set -euo pipefail
export LC_ALL=C

HERE=$(cd "$(dirname "$0")" && pwd)
LIST=$HERE/python-test-data.tsv
REPO_URL=https://raw.githubusercontent.com/python/pythontestdotnet/a226968296ab3054903aa4d0b453714310ebf3e7/www
SITE_URL=http://www.pythontest.net

usage() {
  cat >&2 <<'EOF'
usage: python-test-data.sh [--cache-dir DIR] [--mirror PREFIX]... (--into-dir DIR | --into-image FILE)

  --cache-dir DIR     files kept between runs
                      (default ${XDG_CACHE_HOME:-~/.cache}/sentry-runtime-tests/python-test-data)
  --mirror PREFIX     a prefix put before the repository's URL, tried after it (repeatable)
  --into-dir DIR      install each file there by its own name, mode 0644
  --into-image FILE   write each file into Lib/test/data of the image's one /root/cpython-* tree,
                      owned by root (run as root)
EOF
  exit 2
}

die() {
  echo "python-test-data: $*" >&2
  exit 1
}

CACHE="${XDG_CACHE_HOME:-${HOME:-/root}/.cache}/sentry-runtime-tests/python-test-data"
MIRRORS=() INTO_DIR="" INTO_IMAGE=""
while (($#)); do
  case $1 in
    --cache-dir) CACHE=${2:-}; shift 2 || usage ;;
    --mirror) [[ -n ${2:-} ]] || usage; MIRRORS+=("$2"); shift 2 ;;
    --into-dir) INTO_DIR=${2:-}; shift 2 || usage ;;
    --into-image) INTO_IMAGE=${2:-}; shift 2 || usage ;;
    -h | --help) usage ;;
    *) echo "python-test-data: unknown argument $1" >&2; usage ;;
  esac
done
[[ -n $CACHE ]] || usage
[[ -n $INTO_DIR || -n $INTO_IMAGE ]] || usage
[[ -z $INTO_DIR || -z $INTO_IMAGE ]] || usage
[[ -z $INTO_IMAGE || -f $INTO_IMAGE ]] || { echo "python-test-data: $INTO_IMAGE is not a file" >&2; exit 2; }
[[ -z $INTO_IMAGE || $(id -u) == 0 ]] || die "writing into an image needs root: its files are root's"
[[ -f $LIST ]] || die "no $LIST"

digest() { sha256sum < "$1" | cut -d' ' -f1; }

# fetch PATH SHA256: the cached file, fetched again where its digest does not match.
fetch() {
  local path=$1 want=$2 cached=$CACHE/$1 url got m urls
  if [[ -f $cached && $(digest "$cached") == "$want" ]]; then
    return 0
  fi
  mkdir -p "$(dirname "$cached")"
  urls=("$REPO_URL/$path")
  for m in "${MIRRORS[@]}"; do urls+=("$m$REPO_URL/$path"); done
  urls+=("$SITE_URL/$path")
  for url in "${urls[@]}"; do
    rm -f "$cached.part"
    curl -fsSL --compressed --retry 3 --retry-all-errors --connect-timeout 30 --speed-limit 1 --speed-time 60 \
      -o "$cached.part" "$url" || continue
    got=$(digest "$cached.part")
    if [[ $got == "$want" ]]; then
      mv "$cached.part" "$cached"
      return 0
    fi
    echo "python-test-data: $url has SHA-256 $got, not $want: refused" >&2
  done
  rm -f "$cached.part"
  die "no source gave $path with SHA-256 $want"
}

paths=() sums=()
while IFS=$'\t' read -r path sum; do
  [[ -z $path || $path == \#* ]] && continue
  [[ $sum =~ ^[0-9a-f]{64}$ ]] || die "the list's line of $path names no SHA-256"
  fetch "$path" "$sum"
  paths+=("$path")
  sums+=("$sum")
done < "$LIST"
((${#paths[@]})) || die "$LIST names no file"
echo "python-test-data: ${#paths[@]} files, each with its SHA-256"

if [[ -n $INTO_DIR ]]; then
  mkdir -p "$INTO_DIR"
  for path in "${paths[@]}"; do
    install -m 0644 "$CACHE/$path" "$INTO_DIR/$(basename "$path")"
  done
  echo "python-test-data: installed into $INTO_DIR"
  exit 0
fi

# Into an image: the one CPython tree under /root, its Lib/test/data, each file written and read back.
command -v debugfs > /dev/null || die "debugfs is not installed"
trees=$(debugfs -R "ls -p /root" "$INTO_IMAGE" 2> /dev/null |
  awk -F/ '$3 ~ /^04/ && $6 ~ /^cpython-/ { print $6 }')
[[ $(wc -l <<< "$trees") == 1 && -n $trees ]] || die "$INTO_IMAGE holds no single /root/cpython-* tree: ${trees:-none}"
DATA=/root/$trees/Lib/test/data
stat=$(debugfs -R "stat $DATA" "$INTO_IMAGE" 2>&1 || true)
grep -q 'Type: directory' <<< "$stat" || die "$INTO_IMAGE holds no directory $DATA"
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
{
  echo "cd $DATA"
  for path in "${paths[@]}"; do
    name=$(basename "$path")
    install -m 0644 -o 0 -g 0 "$CACHE/$path" "$STAGE/$name"
    echo "rm $name"
    echo "write $STAGE/$name $name"
  done
} > "$STAGE/cmds"
debugfs -w -f "$STAGE/cmds" "$INTO_IMAGE" > "$STAGE/debugfs.out" 2>&1 || die "debugfs failed: $(tail -n 5 "$STAGE/debugfs.out")"
# debugfs reports a failed write on its output, not in its status: read each file back.
for i in "${!paths[@]}"; do
  name=$(basename "${paths[$i]}")
  got=$(debugfs -R "cat $DATA/$name" "$INTO_IMAGE" 2> /dev/null | sha256sum | cut -d' ' -f1)
  [[ $got == "${sums[$i]}" ]] || die "$DATA/$name reads back with SHA-256 $got, not ${sums[$i]}"
done
e2fsck -fn "$INTO_IMAGE" > "$STAGE/e2fsck.out" 2>&1 ||
  { cat "$STAGE/e2fsck.out" >&2; die "e2fsck -fn finds faults in $INTO_IMAGE"; }
echo "python-test-data: written into $INTO_IMAGE:$DATA"
