#!/usr/bin/env bash
# Build the census image from the Dockerfile beside this script and export it as one ext4 file,
# census.ext4, with its manifest: the tag, the image id, the build time, each distribution package
# and each global npm module with its version. A run cites the manifest. The census image is also
# the root image of gVisor's syscall tests: never replace one in place, build a new one.
set -euo pipefail
export LC_ALL=C

usage() {
  cat >&2 <<'EOF'
usage: scripts/sentry-census/build-image.sh --work-dir DIR [--tag sentry-census:YYYYMMDD] [--size 32G]
  http_proxy, https_proxy and no_proxy, when set, are passed to the build.
EOF
  exit 2
}
WORK="" TAG="sentry-census:$(date -u +%Y%m%d)" SIZE=32G
while (($#)); do
  case $1 in
    --work-dir) WORK=${2:-}; shift 2 || usage ;;
    --tag) TAG=${2:-}; shift 2 || usage ;;
    --size) SIZE=${2:-}; shift 2 || usage ;;
    *) usage ;;
  esac
done
[[ -n $WORK ]] || usage
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$WORK"
WORK=$(cd "$WORK" && pwd)
[[ ! -e $WORK/census.ext4 ]] || { echo "$WORK/census.ext4 exists: build into a new directory" >&2; exit 2; }
for tool in docker mkfs.ext4 tar python3; do
  command -v "$tool" > /dev/null || { echo "the host lacks $tool" >&2; exit 1; }
done

rm -rf "$WORK/context" "$WORK/rootfs"
mkdir -p "$WORK/context" "$WORK/rootfs"
cp "$HERE/Dockerfile" "$WORK/context/"
[[ ! -d $HERE/image ]] || cp -a "$HERE/image" "$WORK/context/"
echo "build-image: docker build $TAG (log in $WORK/build.log)"
if ! docker build --network host --build-arg http_proxy="${http_proxy:-}" --build-arg https_proxy="${https_proxy:-}" \
  --build-arg no_proxy="${no_proxy:-}" -t "$TAG" "$WORK/context" > "$WORK/build.log" 2>&1; then
  tail -30 "$WORK/build.log" >&2
  exit 1
fi
container=$(docker create "$TAG")
docker export "$container" | tar -C "$WORK/rootfs" -xf -
docker rm "$container" > /dev/null
truncate -s "$SIZE" "$WORK/census.ext4"
mkfs.ext4 -q -F -d "$WORK/rootfs" -L census "$WORK/census.ext4"

{
  echo "tag $TAG"
  echo "image $(docker image inspect -f '{{.Id}}' "$TAG")"
  echo "built $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  python3 - "$WORK/rootfs" <<'PY'
import glob
import json
import os
import sys

root = sys.argv[1]
packages = {}
with open(os.path.join(root, "var/lib/dpkg/status"), encoding="utf-8", errors="replace") as f:
    for block in f.read().split("\n\n"):
        fields = dict(line.split(": ", 1) for line in block.splitlines() if ": " in line and not line[0].isspace())
        if fields.get("Status", "").endswith(" installed") and "Package" in fields:
            packages[fields["Package"]] = fields.get("Version", "?")
for name in sorted(packages):
    print("deb %s %s" % (name, packages[name]))
modules = os.path.join(root, "usr/local/lib/node_modules")
for path in sorted(glob.glob(os.path.join(modules, "*", "package.json")) + glob.glob(os.path.join(modules, "@*", "*", "package.json"))):
    with open(path) as f:
        info = json.load(f)
    print("npm %s %s" % (info.get("name", "?"), info.get("version", "?")))
PY
} > "$WORK/census.manifest"
echo "built $WORK/census.ext4: $(grep -c '^deb ' "$WORK/census.manifest") packages, manifest $WORK/census.manifest"
