#!/usr/bin/env bash
# Certificates for the internal hops' mutual TLS, from one CA: what a drill deploys and what the
# TLS crate's tests read. Not for a production node, whose certificates come from the deployment's
# own CA.
#
# usage: scripts/tls-certs.sh [--days N | --minutes N] [--keep-short-ca] <dir> <name>[=<san>,<san>...]...
#
# Makes <dir>/ca.crt and <dir>/ca.key unless they exist (an existing CA is kept, so a later call
# adds names under the same trust), then, for each name, <name>.crt and <name>.key: an EC P-256
# key (PKCS#8) and a certificate the CA signs for server and client authentication. Each is valid
# for the name itself, localhost, 127.0.0.1, ::1 and every SAN named (an address or a DNS name).
# --minutes N makes certificates that end N minutes from now, under a CA that is there: a drill's
# renewals. A key moves into place before its certificate.
# Every certificate is valid for --days [3650] days, so a long-lived lab kit does not expire under
# its drills; a CA made here is valid for twice that, so names added under it for --days after it
# was made end before it does. A kept CA that expires before --days runs out is refused (exit 1),
# since what it would sign outlives its issuer and stops verifying when the CA expires (a kit made
# by an older script with a short-lived CA); --keep-short-ca signs under it anyway, with a
# warning. Keys are mode 0600.
set -euo pipefail
export LC_ALL=C

usage() { sed -n '/^# usage:/,/^# .*Keys are mode 0600/{s/^# \{0,1\}//;p;}' "$0" >&2; exit 2; }
days=3650
minutes=""
keep_short_ca=0
while (( $# > 0 )); do
  case "$1" in
    --days) [[ -n "${2:-}" ]] || usage; days="$2"; shift 2 ;;
    --minutes) [[ -n "${2:-}" ]] || usage; minutes="$2"; days=1; shift 2 ;;
    --keep-short-ca) keep_short_ca=1; shift ;;
    *) break ;;
  esac
done
[[ "${days}" =~ ^[1-9][0-9]*$ ]] || { echo "$0: --days takes a positive number of days, not '${days}'" >&2; exit 2; }
[[ -z "${minutes}" || "${minutes}" =~ ^[1-9][0-9]*$ ]] \
  || { echo "$0: --minutes takes a positive number of minutes, not '${minutes}'" >&2; exit 2; }
(( $# >= 2 )) || usage
dir="$1"
shift
[[ -z "${minutes}" || -s "${dir}/ca.key" ]] || { echo "$0: --minutes needs the CA of an earlier call in ${dir}" >&2; exit 2; }
command -v openssl > /dev/null || { echo "$0: openssl is not installed" >&2; exit 2; }
for spec in "$@"; do
  name="${spec%%=*}"
  [[ "${name}" =~ ^[A-Za-z0-9][A-Za-z0-9.-]*$ ]] || { echo "$0: '${name}' is no certificate name" >&2; exit 2; }
done

umask 077
mkdir -p "${dir}"
work="$(mktemp -d "${dir}/.tls.XXXXXX")"
trap 'rm -rf "${work}"' EXIT

if [[ ! -s "${dir}/ca.crt" || ! -s "${dir}/ca.key" ]]; then
  openssl ecparam -name prime256v1 -genkey -noout -out "${work}/ca.key"
  openssl req -x509 -new -key "${work}/ca.key" -sha256 -days "$(( days * 2 ))" \
    -subj "/CN=agentrun internal CA" \
    -addext "basicConstraints=critical,CA:TRUE" \
    -addext "keyUsage=critical,keyCertSign,cRLSign" \
    -out "${work}/ca.crt" 2> /dev/null
  mv "${work}/ca.key" "${dir}/ca.key"
  mv "${work}/ca.crt" "${dir}/ca.crt"
  chmod 0644 "${dir}/ca.crt"
elif ! openssl x509 -checkend "$(( days * 86400 ))" -noout -in "${dir}/ca.crt" > /dev/null; then
  ca_end="$(openssl x509 -enddate -noout -in "${dir}/ca.crt" | sed 's/^notAfter=//')"
  if (( keep_short_ca )); then
    echo "$0: WARN the kept CA ${dir}/ca.crt expires ${ca_end}, before the ${days} days of what it signs now" >&2
  else
    echo "$0: the kept CA ${dir}/ca.crt expires ${ca_end}, before the ${days} days of what it would sign:" \
      "make the kit's CA again (remove ca.crt, ca.key and the certificates it signed), give --days that" \
      "ends before it, or --keep-short-ca" >&2
    exit 1
  fi
fi

names=()
life="${days} days"
[[ -z "${minutes}" ]] || life="${minutes} minutes"
for spec in "$@"; do
  name="${spec%%=*}"
  extra=""
  [[ "${spec}" == *=* ]] && extra="${spec#*=}"
  sans="DNS:${name},DNS:localhost,IP:127.0.0.1,IP:::1"
  IFS=, read -r -a listed <<< "${extra},"
  for san in ${listed[@]+"${listed[@]}"}; do
    [[ -n "${san}" ]] || continue
    if [[ "${san}" =~ ^[0-9.]+$ || "${san}" == *:* ]]; then
      sans="${sans},IP:${san}"
    else
      sans="${sans},DNS:${san}"
    fi
  done
  openssl ecparam -name prime256v1 -genkey -noout -out "${work}/${name}.key.sec1"
  openssl pkcs8 -topk8 -nocrypt -in "${work}/${name}.key.sec1" -out "${work}/${name}.key"
  openssl req -new -key "${work}/${name}.key" -subj "/CN=${name}" -out "${work}/${name}.csr" 2> /dev/null
  printf 'basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth,clientAuth\nsubjectAltName=%s\n' \
    "${sans}" > "${work}/${name}.ext"
  if [[ -n "${minutes}" ]]; then
    # `x509 -req` counts in days; `ca` takes an instant, and wants a database for it.
    : > "${work}/index.txt"
    openssl rand -hex 16 > "${work}/serial"
    printf '[ca]\ndefault_ca=d\n[d]\ndatabase=%s\nserial=%s\nnew_certs_dir=%s\npolicy=p\n[p]\ncommonName=supplied\n' \
      "${work}/index.txt" "${work}/serial" "${work}" > "${work}/ca.cnf"
    end="$(date -u -d "+${minutes} minutes" +%Y%m%d%H%M%SZ 2> /dev/null || date -u -v "+${minutes}M" +%Y%m%d%H%M%SZ)"
    openssl ca -batch -notext -config "${work}/ca.cnf" -in "${work}/${name}.csr" -cert "${dir}/ca.crt" \
      -keyfile "${dir}/ca.key" -md sha256 -enddate "${end}" -extfile "${work}/${name}.ext" \
      -out "${work}/${name}.crt" 2> "${work}/ca.log" || { cat "${work}/ca.log" >&2; exit 1; }
  else
    openssl x509 -req -in "${work}/${name}.csr" -CA "${dir}/ca.crt" -CAkey "${dir}/ca.key" \
      -CAcreateserial -CAserial "${work}/ca.srl" -sha256 -days "${days}" \
      -extfile "${work}/${name}.ext" -out "${work}/${name}.crt" 2> /dev/null
  fi
  mv "${work}/${name}.key" "${dir}/${name}.key"
  mv "${work}/${name}.crt" "${dir}/${name}.crt"
  chmod 0644 "${dir}/${name}.crt"
  names+=("${name}")
done
echo "${dir}: ca.crt and ${#names[@]} certificate(s), ${life}: ${names[*]}"
