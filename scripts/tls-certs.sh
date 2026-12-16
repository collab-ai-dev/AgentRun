#!/usr/bin/env bash
# Makes the certificates a test cell's TLS needs: one CA and, for each name, a certificate and key
# that serve and dial as that name, on loopback too.
#
#   scripts/tls-certs.sh <dir> <name>...
#
# Writes <dir>/ca.crt and <dir>/ca.key once (an existing CA is kept, so a later call adds names
# under the same trust), then <dir>/<name>.crt and <dir>/<name>.key for each name. Every key is
# 0600. The certificates are for a test run only: an ECDSA P-256 CA valid for 30 days.
set -euo pipefail
export LC_ALL=C

usage() { echo "usage: $0 <dir> <name>..." >&2; exit 2; }
(( $# >= 2 )) || usage
dir="$1"
shift
command -v openssl > /dev/null || { echo "$0: openssl is not installed" >&2; exit 2; }
for name in "$@"; do
  [[ "${name}" =~ ^[A-Za-z0-9][A-Za-z0-9.-]*$ ]] || { echo "$0: '${name}' is no certificate name" >&2; exit 2; }
done

umask 077
mkdir -p "${dir}"
work="$(mktemp -d "${dir}/.tls.XXXXXX")"
trap 'rm -rf "${work}"' EXIT

if [[ ! -s "${dir}/ca.crt" || ! -s "${dir}/ca.key" ]]; then
  openssl ecparam -name prime256v1 -genkey -noout -out "${work}/ca.key"
  openssl req -x509 -new -key "${work}/ca.key" -sha256 -days 30 \
    -subj "/CN=agentrun test CA" \
    -addext "basicConstraints=critical,CA:TRUE" \
    -addext "keyUsage=critical,keyCertSign,cRLSign" \
    -out "${work}/ca.crt" 2> /dev/null
  mv "${work}/ca.key" "${dir}/ca.key"
  mv "${work}/ca.crt" "${dir}/ca.crt"
  chmod 0644 "${dir}/ca.crt"
fi

for name in "$@"; do
  key="${work}/${name}.key"
  openssl ecparam -name prime256v1 -genkey -noout -out "${key}"
  openssl req -new -key "${key}" -subj "/CN=${name}" -out "${work}/${name}.csr" 2> /dev/null
  cat > "${work}/${name}.ext" <<EXT
basicConstraints=critical,CA:FALSE
keyUsage=critical,digitalSignature,keyEncipherment
extendedKeyUsage=serverAuth,clientAuth
subjectAltName=DNS:${name},DNS:localhost,IP:127.0.0.1,IP:::1
EXT
  openssl x509 -req -in "${work}/${name}.csr" -CA "${dir}/ca.crt" -CAkey "${dir}/ca.key" \
    -CAcreateserial -CAserial "${work}/ca.srl" -sha256 -days 30 \
    -extfile "${work}/${name}.ext" -out "${work}/${name}.crt" 2> /dev/null
  mv "${key}" "${dir}/${name}.key"
  mv "${work}/${name}.crt" "${dir}/${name}.crt"
  chmod 0644 "${dir}/${name}.crt"
done
echo "${dir}: ca.crt and $(( $# )) certificate(s): $*"
