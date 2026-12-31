#!/usr/bin/env bash
# The twenty application templates of the acceptance kit, made once.
#
# usage: scripts/lab/kit-app-templates.sh --oci LAYOUT --out DIR [--bin DIR] [--templates N]
#          [--data-mib N] [--template-size SIZE] [--ready-secs N] [--dev-shm-mib N]
#          [--settle-secs N] [--tenant ID] [--image-env NAME=VALUE]... [--files DIR] [--rebuild]
#
# An acceptance run reads the directory this makes from AGENTRUN_ACCEPTANCE_APP_TEMPLATES; the
# application burst sends its creates of these templates in turn. Defaults: 20 templates, 50 MiB
# of data each, an 8G disk, 300 s readiness, a 2048 MiB /dev/shm, a 60 s settle
# (AIO_SETTLE_SECS), and tenant t0a1b2c3, the tenant the acceptance nodes serve, which the
# encoder writes the objects for. --image-env adds a variable to the environment of every image
# (DISABLE_VNC=true turns the desktop off), and --files the layers <i>-*.tar.gz of a directory to
# template i, a replay's files among them. --bin holds agentrun-oci-template and agentrun-remote-image
# (default: the release build of this tree).
#
# It writes <out>/<key>/ and links <out>/current to it:
#   objects/                        every template's objects, each manifest named by its digest,
#                                   all over one shared AIO layer
#   reports/                        the business images' description, every produce and encode report
#   templates-firecracker.toml      the node file's [template.artifacts.biz-<i>] tables, one file
#   templates-cloud-hv.toml         per backend: the root's manifest, the image's own start with
#                                   the /dev/shm, and a readiness check of the gateway
#   settle.toml                     [template.startup_settle]
#   templates.json                  {gateway_port, business_port, tenant, templates: [{name, id}…]}:
#                                   business i answers i
#   tools.sha256                    the digests of the two image tools that made the objects
#
# <key> is the first 16 hex digits of the sha256 of the AIO layout's index.json and
# `templates=… data_mib=… size=… tenant=… port=9900 erofs`, then each --image-env and the digest of
# the --files, where there are any. A directory of that key made whole
# (it holds `done`) is taken as it is; --rebuild makes it again. The encoder's own version is not
# in the key: a node that cannot read the objects fails its scenario loudly, and --rebuild then
# makes them with the encoder at hand, so after an encoder change rebuild by hand. One run at a
# time holds <out>/.lock. The work directory is on the kit's filesystem, so the business layout
# can hard-link the AIO image's blobs. The tables are written again on every run, the whole tree
# is made readable by every node process (an unprivileged one too), and the last line printed is
# the one the kit's environment adds.
set -euo pipefail
export LC_ALL=C

usage() {
  sed -n '4,6p' "$0" | sed 's/^# \{0,1\}//' >&2
  exit 2
}

die() {
  printf 'kit-app-templates: %s\n' "$*" >&2
  exit 1
}

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
oci=
out=
bin="${CARGO_TARGET_DIR:-${root}/target}/release"
templates=20
data_mib=50
template_size=8G
ready_secs=300
dev_shm_mib=2048
settle_secs="${AIO_SETTLE_SECS:-60}"
tenant=t0a1b2c3
rebuild=0
image_env=()
files=

while (($#)); do
  case "$1" in
    --oci) oci="${2:-}"; shift 2 || usage ;;
    --out) out="${2:-}"; shift 2 || usage ;;
    --bin) bin="${2:-}"; shift 2 || usage ;;
    --templates) templates="${2:-}"; shift 2 || usage ;;
    --data-mib) data_mib="${2:-}"; shift 2 || usage ;;
    --template-size) template_size="${2:-}"; shift 2 || usage ;;
    --ready-secs) ready_secs="${2:-}"; shift 2 || usage ;;
    --dev-shm-mib) dev_shm_mib="${2:-}"; shift 2 || usage ;;
    --settle-secs) settle_secs="${2:-}"; shift 2 || usage ;;
    --tenant) tenant="${2:-}"; shift 2 || usage ;;
    --image-env) [[ "${2:-}" == ?*=* ]] || usage; image_env+=("$2"); shift 2 ;;
    --files) files="${2:-}"; [[ -n "${files}" ]] || usage; shift 2 ;;
    --rebuild) rebuild=1; shift ;;
    -h|--help) usage ;;
    *) usage ;;
  esac
done
[[ -n "${oci}" && -n "${out}" ]] || usage
for number in "${templates}" "${data_mib}" "${ready_secs}" "${dev_shm_mib}" "${settle_secs}"; do
  [[ "${number}" =~ ^[0-9]+$ && "${number}" -gt 0 ]] || usage
done
(( ready_secs <= 1800 )) || die "--ready-secs is at most 1800: a start's readiness waits at most 1800 s"
[[ "${tenant}" =~ ^[a-z0-9]{8}$ ]] || die "--tenant ${tenant} is not a tenant ID (8 of [a-z0-9])"
[[ "${template_size}" =~ ^[0-9]+[KMGT]?$ ]] || die "--template-size ${template_size} is not a size"

[[ "$(uname -s)" == Linux ]] || die "Linux only: the producer builds ext4 and EROFS images"
for command in jq python3 sha256sum flock realpath cp; do
  command -v "${command}" > /dev/null || die "needs ${command}"
done
for tool in agentrun-oci-template agentrun-remote-image; do
  [[ -x "${bin}/${tool}" ]] || die "${bin}/${tool} is missing; build agentrun-image-tools or name --bin"
done
[[ -f "${oci}/index.json" ]] || die "${oci} is not an OCI layout"

# The library is written for drills, which run without errexit: source it so.
set +e
# shellcheck source=../acceptance-lib.sh
source "${root}/scripts/acceptance-lib.sh" || die "scripts/acceptance-lib.sh does not source"
# shellcheck source=../aio-templates.sh
source "${root}/scripts/aio-templates.sh" || die "scripts/aio-templates.sh does not source"
set -e
export ACC_OVERLAY_TENANT="${tenant}"

oci=$(realpath "${oci}")
mkdir -p "${out}"
out=$(realpath "${out}")
bin=$(realpath "${bin}")

exec 9> "${out}/.lock"
if ! flock -n 9; then
  printf 'kit-app-templates: another run holds %s/.lock; waiting\n' "${out}" >&2
  flock 9
fi

image_options=()
files_digest=
for variable in ${image_env[@]+"${image_env[@]}"}; do
  image_options+=(--env "${variable}")
done
if [[ -n "${files}" ]]; then
  files=$(realpath "${files}")
  files_digest=$(aio_files_digest "${files}") || die "${files} is no directory of layers"
  image_options+=(--files "${files}")
fi

key=$({ cat "${oci}/index.json"
        printf 'templates=%s data_mib=%s size=%s tenant=%s port=%s erofs\n' \
          "${templates}" "${data_mib}" "${template_size}" "${tenant}" "${AIO_BUSINESS_PORT}"
        for variable in ${image_env[@]+"${image_env[@]}"}; do printf 'env=%q\n' "${variable}"; done
        if [[ -n "${files}" ]]; then printf 'files=%s\n' "${files_digest}"; fi
      } | sha256sum | cut -c1-16)
dir="${out}/${key}"

if [[ -f "${dir}/done" && "${rebuild}" == 0 ]]; then
  printf 'kit-app-templates: %s was made whole; taken as it is\n' "${dir}" >&2
else
  if [[ -e "${dir}" ]]; then
    chmod -R u+w "${dir}"
    rm -rf "${dir}"
  fi
  work="${out}/.work-${key}"
  if [[ -e "${work}" ]]; then
    chmod -R u+w "${work}"
    rm -rf "${work}"
  fi
  mkdir -p "${work}"
  # Nothing of a build that failed is kept.
  trap 'chmod -R u+w "${work}" "${dir}.staging" 2>/dev/null || true; rm -rf "${work}" "${dir}.staging"' EXIT

  started=$(acc_now_ms)
  aio_business_images "${oci}" "${work}/layout" "${templates}" "${data_mib}" "${work}/businesses.json" \
    ${image_options[@]+"${image_options[@]}"} || die "the business images were not written"
  aio_make_templates "${bin}" "${work}/layout" "${work}/businesses.json" "${templates}" \
    "${template_size}" "${work}/templates" || die "the templates were not made"
  built="${AIO_TEMPLATES}"

  staging="${dir}.staging"
  mkdir -p "${staging}/reports"
  cp -al "${built}/objects" "${staging}/objects"
  cp -a "${built}/reports/." "${staging}/reports/"
  cp "${built}/templates.tsv" "${staging}/templates.tsv"
  chmod -R u+w "${staging}"
  (cd "${bin}" && sha256sum agentrun-oci-template agentrun-remote-image) > "${staging}/tools.sha256"
  printf 'kit-app-templates: %s templates built in %s s\n' "${templates}" \
    "$(( ($(acc_now_ms) - started) / 1000 ))" >&2
  mv -T "${staging}" "${dir}"
  touch "${dir}/done"
  trap - EXIT
  chmod -R u+w "${work}"
  rm -rf "${work}"
fi

# The tables, written again on every run, each to a .tmp and renamed.
write() { # <file> <command…>
  local file="$1"
  shift
  "$@" > "${file}.tmp"
  mv -f "${file}.tmp" "${file}"
}
write "${dir}/templates-firecracker.toml" \
  aio_template_tables "${dir}" "${dir}/objects" firecracker "${ready_secs}" "${dev_shm_mib}"
write "${dir}/templates-cloud-hv.toml" \
  aio_template_tables "${dir}" "${dir}/objects" cloud-hv "${ready_secs}" "${dev_shm_mib}"
write "${dir}/settle.toml" aio_settle_table "${settle_secs}"
write "${dir}/templates.json" \
  jq -n --rawfile rows "${dir}/templates.tsv" --argjson gateway "${AIO_GATEWAY_PORT}" \
    --argjson business "${AIO_BUSINESS_PORT}" --arg tenant "${tenant}" '
    {gateway_port: $gateway, business_port: $business, tenant: $tenant,
     templates: [$rows | split("\n")[] | select(length > 0) | split("\t")
                 | {name: .[0], id: .[1]}]}'
for file in templates-firecracker.toml templates-cloud-hv.toml settle.toml; do
  python3 -I -c 'import sys, tomllib; tomllib.load(open(sys.argv[1], "rb"))' "${dir}/${file}" \
    || die "${dir}/${file} does not parse"
done

ln -sfn "${key}" "${out}/.current.tmp"
mv -fT "${out}/.current.tmp" "${out}/current"
chmod -R a+rX "${dir}"
chmod a+rX "${out}"

echo "export AGENTRUN_ACCEPTANCE_APP_TEMPLATES=${out}/current"
