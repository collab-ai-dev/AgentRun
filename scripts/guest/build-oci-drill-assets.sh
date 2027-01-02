#!/usr/bin/env bash
# The archive that the drill of a CRI pod reads in its guest, which reaches no registry: containerd's
# static release with its runc shim, crictl, four plugins of the container network interface, and the
# two images. Each is pinned by its version, each release's file is checked against the digest that is
# published beside it, and <out>.manifest records what the archive holds.
#
#   scripts/guest/build-oci-drill-assets.sh --out FILE [--work DIR]
#
# The census's runner takes the archive with --oci-assets.
set -euo pipefail
export LC_ALL=C

CONTAINERD_VERSION=2.2.2
CRICTL_VERSION=1.37.0
CNI_VERSION=1.10.0
IMAGES=(registry.k8s.io/pause:3.10 docker.io/library/alpine:3.20)

usage() { sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//' >&2; exit 2; }
die() { echo "build-oci-drill-assets.sh: $*" >&2; exit 1; }
out="" work=""
while (($#)); do
  case $1 in
    --out) out=${2:-}; shift 2 || usage ;;
    --work) work=${2:-}; shift 2 || usage ;;
    *) usage ;;
  esac
done
[[ -n $out ]] || usage
[[ ! -e $out && ! -e $out.manifest ]] || die "$out exists: an archive is never built over another"
for tool in curl docker tar sha256sum; do
  command -v "$tool" > /dev/null || die "the host lacks $tool"
done
if [[ -z $work ]]; then
  work=$(mktemp -d)
  trap 'rm -rf "${work:?}"' EXIT
fi
mkdir -p "$work/fetched" "$work/unpacked" "$work/tree/bin" "$work/tree/cni" "$work/tree/images"

fetch() { # fetch URL SUFFIX: the file, which hashes to the digest published at URL.SUFFIX
  local name=${1##*/} want have
  curl -fsSL --retry 3 -o "$work/fetched/$name" "$1" || die "cannot fetch $1"
  want=$(curl -fsSL --retry 3 "$1.$2" | cut -d' ' -f1) || die "cannot fetch $1.$2"
  have=$(sha256sum "$work/fetched/$name" | cut -d' ' -f1)
  [[ $have == "$want" ]] || die "$1 hashes to $have, not to the published $want"
  echo "release $name $have" >> "$work/manifest"
}

: > "$work/manifest"
releases=https://github.com
fetch "$releases/containerd/containerd/releases/download/v$CONTAINERD_VERSION/containerd-static-$CONTAINERD_VERSION-linux-amd64.tar.gz" sha256sum
fetch "$releases/kubernetes-sigs/cri-tools/releases/download/v$CRICTL_VERSION/crictl-v$CRICTL_VERSION-linux-amd64.tar.gz" sha256
fetch "$releases/containernetworking/plugins/releases/download/v$CNI_VERSION/cni-plugins-linux-amd64-v$CNI_VERSION.tgz" sha256
for archive in "$work"/fetched/*; do
  tar -xzf "$archive" --no-same-owner -C "$work/unpacked"
done
for program in containerd ctr containerd-shim-runc-v2; do
  cp "$work/unpacked/bin/$program" "$work/tree/bin/"
done
cp "$work/unpacked/crictl" "$work/tree/bin/"
for plugin in bridge host-local loopback portmap; do
  cp "$work/unpacked/$plugin" "$work/tree/cni/"
done
for image in "${IMAGES[@]}"; do
  docker pull --quiet --platform linux/amd64 "$image" > /dev/null || die "cannot pull $image"
  name=${image##*/}
  docker save --output "$work/tree/images/${name/:/-}.tar" "$image"
  echo "image $image $(docker image inspect --format '{{.Id}}' "$image")" >> "$work/manifest"
done
(cd "$work/tree" && find . -type f | sort | xargs sha256sum | sed 's/^/file /') >> "$work/manifest"
mkdir -p "$(dirname "$out")"
tar -C "$work/tree" --sort=name --owner=0 --group=0 --numeric-owner -cf "$out" bin cni images
{ echo "archive $(sha256sum "$out" | cut -d' ' -f1)"; cat "$work/manifest"; } > "$out.manifest"
echo "built $out: $(du -m "$out" | cut -f1) MiB, manifest $out.manifest"
