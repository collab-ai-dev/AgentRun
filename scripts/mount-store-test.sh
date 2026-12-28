#!/usr/bin/env bash
# Runs the mount server's volume over a real S3 server: what it signs, how it pages, and how it
# judges a condition is its own, and every other test of the volume meets this repository's store.
#
# Usage: scripts/mount-store-test.sh [--image IMAGE]
#
#   --image IMAGE   the store's image, one that this host already holds
#                   [minio/minio, else rustfs/rustfs:latest]
#
# The store is one container of this run, on loopback and with its data in memory, removed at the
# end. Its credential is new for each run.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

image=""
while (( $# )); do
  case "$1" in
    --image) image="${2:?--image names an image}"; shift 2 ;;
    -h | --help) sed -n '2,13s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
for held in ${image:-minio/minio rustfs/rustfs:latest}; do
  docker image inspect "${held}" > /dev/null 2>&1 && image="${held}" && break
  image=""
done
[[ -n "${image}" ]] || { echo "this host holds no S3 server's image: name one with --image" >&2; exit 2; }

# shellcheck source=acceptance-lib.sh
source scripts/acceptance-lib.sh
scratch="$(mktemp -d)"
name="agentrun-mount-store-$$"
access="mount$$"
secret="$(od -An -N20 -tx1 /dev/urandom | tr -d ' \n')"
finish() {
  docker rm -f "${name}" > /dev/null 2>&1 || true
  rm -r "${scratch}"
}
trap finish EXIT

store=(docker run -d --rm --name "${name}" -p 127.0.0.1::9000 --tmpfs /data:size=1g --env-file "${scratch}/env")
case "${image}" in
  *rustfs*)
    (umask 077 && printf 'RUSTFS_ACCESS_KEY=%s\nRUSTFS_SECRET_KEY=%s\nRUSTFS_VOLUMES=/data\nRUSTFS_ADDRESS=0.0.0.0:9000\n' \
      "${access}" "${secret}" > "${scratch}/env")
    store+=(--user 0:0 "${image}") ;;
  *)
    (umask 077 && printf 'MINIO_ROOT_USER=%s\nMINIO_ROOT_PASSWORD=%s\n' "${access}" "${secret}" > "${scratch}/env")
    store+=("${image}" server /data) ;;
esac
"${store[@]}" > /dev/null
endpoint="http://$(docker port "${name}" 9000/tcp | head -n 1)"
acc_s3_bucket "${endpoint}" volume "${access}" "${secret}" us-east-1

echo "the store is ${image} at ${endpoint}"
AGENTRUN_TEST_S3_ENDPOINT="${endpoint}" AGENTRUN_TEST_S3_BUCKET=volume \
  AGENTRUN_TEST_S3_ACCESS_KEY="${access}" AGENTRUN_TEST_S3_SECRET_KEY="${secret}" \
  cargo test --locked -p agentrun-mount-server --lib -- --ignored a_real_store
