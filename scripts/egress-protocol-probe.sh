#!/usr/bin/env bash
# Controlled protocol fixtures in the witness namespace, and a guest's check of them.
#
#   egress-protocol-probe.sh serve NETNS V4 V6 DIR QUIC
#   egress-protocol-probe.sh check CLI ENDPOINT TOKEN_FILE SANDBOX V4 V6 REPORT
#
# `serve` makes, in DIR (which must not exist), a git repository served over SSH on ports 22
# and 443, a QUIC peer on 8443 and a MySQL fixture that upgrades to TLS on 80 and 3306 of both
# addresses, plus the tools a guest needs to use them over HTTP on V4:8080; it prints `serving
# protocol targets` once all are ready and runs until it is stopped. `check` runs the guest's
# probe of them in SANDBOX, writes its answer to REPORT and succeeds only when all ten checks
# pass. Judged by its exit status; starts no node.
set -euo pipefail
export LC_ALL=C

usage() {
  echo "usage: egress-protocol-probe.sh serve NETNS V4 V6 DIR QUIC | check CLI ENDPOINT TOKEN_FILE SANDBOX V4 V6 REPORT" >&2
  exit 2
}
here="$(cd "$(dirname "$0")" && pwd)"

serve() {
  local netns="$1" v4="$2" v6="$3" dir="$4" quic="$5" keys git ssh client_key lib loader tool name ready
  mkdir "${dir}"
  dir="$(cd "${dir}" && pwd)"
  keys="$(mktemp -d /run/egress-protocol-keys.XXXXXX)"
  # shellcheck disable=SC2064
  trap "jobs -p | xargs -r kill 2>/dev/null || true; wait 2>/dev/null || true; rm -f '${keys}/host-key' '${keys}/host-key.pub' '${keys}/authorized-keys'; rmdir '${keys}' 2>/dev/null || true" EXIT
  trap 'exit 0' TERM INT
  mkdir "${dir}/public" "${dir}/public/lib" "${dir}/repo"
  git="$(command -v git)"

  # The fixture repository.
  printf 'transport fixture\n' > "${dir}/repo/payload"
  git -C "${dir}/repo" init -q
  git -C "${dir}/repo" add payload
  GIT_AUTHOR_NAME=TransportProbe GIT_AUTHOR_EMAIL=probe@example.invalid \
    GIT_COMMITTER_NAME=TransportProbe GIT_COMMITTER_EMAIL=probe@example.invalid \
    git -C "${dir}/repo" commit -q -m fixture

  # A host key, and a client key whose test-only credential permits reading only the fixture
  # repository.
  ssh-keygen -q -t ed25519 -N '' -f "${keys}/host-key"
  client_key="${dir}/public/client-key"
  ssh-keygen -q -t ed25519 -N '' -f "${client_key}"
  printf 'restrict,command="%s upload-pack %s" %s\n' "${git}" "${dir}/repo" "$(cat "${client_key}.pub")" \
    > "${keys}/authorized-keys"
  chmod 0600 "${keys}/authorized-keys"
  cat > "${dir}/sshd.conf" <<EOF
Port 22
Port 443
ListenAddress ${v4}
ListenAddress ${v6}
HostKey ${keys}/host-key
PidFile ${dir}/sshd.pid
AuthorizedKeysFile ${keys}/authorized-keys
PermitRootLogin prohibit-password
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM yes
AllowTcpForwarding no
X11Forwarding no
PermitTunnel no
LogLevel VERBOSE
EOF

  # What a guest downloads: the QUIC program, the host's git and ssh with every library that they
  # name and the loader that starts them, whatever C library the guest's image has, the test CA and
  # the client key.
  ssh="$(command -v ssh)"
  while read -r lib; do
    cp -L "${lib}" "${dir}/public/lib/"
  done < <(ldd "${quic}" "${git}" "${ssh}" | awk '$2 == "=>" && $3 ~ /^\// { print $3 }' | sort -u)
  loader="$(ldd "${git}" | awk '$1 ~ /^\/.*\/ld-linux/ { print $1 }')"
  cp -L "${loader}" "${dir}/public/lib/loader"
  for tool in "quic=${quic}" "git=${git}" "ssh=${ssh}"; do
    name="${tool%%=*}"
    cp "${tool#*=}" "${dir}/public/lib/${name}.bin"
    # A tool that starts another finds it by this name: it runs under the loader as well.
    printf '#!/bin/sh\nd="$(dirname "$0")/lib"\nexec "$d/loader" --library-path "$d" --argv0 %s "$d/%s.bin" "$@"\n' \
      "${name}" "${name}" > "${dir}/public/${name}"
    chmod 0755 "${dir}/public/${name}"
  done
  "${here}/tls-certs.sh" "${dir}/tls" peer
  cp "${dir}/tls/ca.crt" "${dir}/public/ca.crt"
  tar -C "${dir}/public" -czf "${dir}/public/tools.tar.gz" git ssh quic lib ca.crt client-key

  ip netns exec "${netns}" /usr/sbin/sshd -D -e -f "${dir}/sshd.conf" > "${dir}/ssh.log" 2>&1 &
  ip netns exec "${netns}" "${quic}" server "${v4}:8443" "${dir}/tls/peer.crt" "${dir}/tls/peer.key" \
    > "${dir}/quic4.log" 2>&1 &
  ip netns exec "${netns}" "${quic}" server "[${v6}]:8443" "${dir}/tls/peer.crt" "${dir}/tls/peer.key" \
    > "${dir}/quic6.log" 2>&1 &
  ip netns exec "${netns}" python3 -I - "${dir}" "${v4}" "${v6}" > "${dir}/fixtures.log" 2>&1 <<'PY' &
import http.server
import os
import socket
import socketserver
import ssl
import struct
import sys
import threading
import time

root, v4, v6 = sys.argv[1], sys.argv[2], sys.argv[3]
public = os.path.join(root, "public")
MAX_PACKET = 4096


class Server(http.server.ThreadingHTTPServer):
    # The witness has no DNS: skip the reverse lookup of the bound address.
    def server_bind(self):
        socketserver.TCPServer.server_bind(self)
        host, port = self.server_address[:2]
        self.server_name = host
        self.server_port = port


class Handler(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=public, **kwargs)

    def log_message(self, format, *args):
        sys.stdout.write("http %s\n" % (format % args))
        sys.stdout.flush()


def read_exact(connection, size):
    data = b""
    while len(data) < size:
        chunk = connection.recv(size - len(data))
        if not chunk:
            raise ConnectionError("the peer closed the connection")
        data += chunk
    return data


def read_packet(connection):
    header = read_exact(connection, 4)
    length = header[0] | header[1] << 8 | header[2] << 16
    if length > MAX_PACKET:
        raise ValueError(f"a packet of {length} bytes")
    return header[3], read_exact(connection, length)


def packet(sequence, body):
    return struct.pack("<I", len(body))[:3] + bytes([sequence]) + body


def mysql(connection, peer):
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(os.path.join(root, "tls", "peer.crt"), os.path.join(root, "tls", "peer.key"))
    try:
        connection.settimeout(10)
        capabilities = 0x200 | 0x800 | 0x8000
        salt = bytes(b % 94 + 33 for b in os.urandom(20))
        greeting = (b"\x0a" + b"8.0-transport-fixture\0" + struct.pack("<I", 1) + salt[:8] + b"\0"
                    + struct.pack("<H", capabilities & 0xFFFF) + bytes([0x21]) + struct.pack("<H", 2)
                    + struct.pack("<H", capabilities >> 16) + bytes([21]) + bytes(10) + salt[8:] + b"\0")
        connection.sendall(packet(0, greeting))
        _, request = read_packet(connection)
        assert len(request) == 32, f"an SSLRequest of {len(request)} bytes"
        assert struct.unpack_from("<I", request)[0] & 0x800, "the SSLRequest does not ask for TLS"
        secure = context.wrap_socket(connection, server_side=True)
        secure.settimeout(10)
        _, query = read_packet(secure)
        assert query == b"\x03SELECT 1", f"the query {query!r}"
        secure.sendall(packet(1, b"transport-ok"))
        secure.close()
        print(f"mysql {peer} ok", flush=True)
    except Exception as error:
        print(f"mysql {peer} {error!r}", flush=True)
    finally:
        try:
            connection.close()
        except OSError:
            pass


def mysql_listener(family, address, port):
    server = socket.socket(family, socket.SOCK_STREAM)
    if family == socket.AF_INET6:
        server.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 1)
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind((address, port))
    server.listen(64)
    while True:
        connection, peer = server.accept()
        threading.Thread(target=mysql, args=(connection, peer), daemon=True).start()


http_server = Server((v4, 8080), Handler)
threading.Thread(target=http_server.serve_forever, daemon=True).start()
# The MySQL fixture on HTTP's customary port tests content routing with a server-first protocol.
for family, address in ((socket.AF_INET, v4), (socket.AF_INET6, v6)):
    for port in (80, 3306):
        threading.Thread(target=mysql_listener, args=(family, address, port), daemon=True).start()
time.sleep(0.5)
print("serving protocol fixtures", flush=True)
while True:
    time.sleep(3600)
PY

  ready=0
  for _ in $(seq 100); do
    if grep -q '"ready"' "${dir}/quic4.log" 2>/dev/null && grep -q '"ready"' "${dir}/quic6.log" 2>/dev/null \
      && grep -q 'serving protocol fixtures' "${dir}/fixtures.log" 2>/dev/null; then
      ready=1
      break
    fi
    sleep 0.1
  done
  if (( ! ready )); then
    echo "the protocol targets did not become ready; see ${dir}" >&2
    exit 1
  fi
  echo "serving protocol targets"
  wait
}

IFS= read -r -d '' check_probe <<'PY' || true
import os
import shutil
import socket
import ssl
import struct
import subprocess
import sys
import tarfile
import urllib.request

v4, v6 = sys.argv[1], sys.argv[2]
root = "/tmp/egress-protocol-probe"


def report(passed, text, detail=""):
    print(f"PASS {text}" if passed else f"FAIL {text}: {detail}", flush=True)


try:
    if not os.path.exists(os.path.join(root, "quic")):
        os.makedirs(root, exist_ok=True)
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        archive = os.path.join(root, "tools.tar.gz")
        with opener.open(f"http://{v4}:8080/tools.tar.gz", timeout=30) as answer, open(archive, "wb") as out:
            shutil.copyfileobj(answer, out)
        with tarfile.open(archive) as tools:
            tools.extractall(root)
    os.chmod(os.path.join(root, "client-key"), 0o600)
except Exception as error:
    print(f"FAIL the protocol tools download: {error!r}", flush=True)

environment = dict(os.environ)
environment.update({
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_EXEC_PATH": root,
    "PATH": root + ":" + os.environ.get("PATH", "/usr/bin:/bin"),
    "GIT_SSH_COMMAND": f"ssh -i {root}/client-key -o IdentitiesOnly=yes -o StrictHostKeyChecking=no "
                       f"-o UserKnownHostsFile=/dev/null -o ConnectTimeout=10",
})

for family, address in ((4, v4), (6, v6)):
    for port in (22, 443):
        target = os.path.join(root, f"clone-{family}-{port}")
        shutil.rmtree(target, ignore_errors=True)
        host = address if family == 4 else f"[{address}]"
        try:
            done = subprocess.run(["git", "clone", "-q", f"ssh://root@{host}:{port}/fixture", target],
                                  env=environment, capture_output=True, text=True, timeout=30)
            with open(os.path.join(target, "payload")) as handle:
                content = handle.read()
            report(content == "transport fixture\n", f"git clone over SSH {address} {port}",
                   f"payload {content!r}; {done.stderr.strip()}")
        except Exception as error:
            report(False, f"git clone over SSH {address} {port}", repr(error))

for family, address in ((4, v4), (6, v6)):
    local = "0.0.0.0:0" if family == 4 else "[::]:0"
    remote = f"{address}:8443" if family == 4 else f"[{address}]:8443"
    try:
        done = subprocess.run([os.path.join(root, "quic"), "client", "--rebind", local, remote,
                               os.path.join(root, "ca.crt")],
                              env=environment, capture_output=True, text=True, timeout=75)
        report(done.returncode == 0, f"QUIC streams and port rebinding {address}",
               f"exit {done.returncode}: {(done.stdout + done.stderr).strip()[-300:]}")
    except Exception as error:
        report(False, f"QUIC streams and port rebinding {address}", repr(error))


def read_exact(connection, size):
    data = b""
    while len(data) < size:
        chunk = connection.recv(size - len(data))
        if not chunk:
            raise ConnectionError("the fixture closed the connection")
        data += chunk
    return data


def read_packet(connection):
    header = read_exact(connection, 4)
    length = header[0] | header[1] << 8 | header[2] << 16
    return header[3], read_exact(connection, length)


def packet(sequence, body):
    return struct.pack("<I", len(body))[:3] + bytes([sequence]) + body


for family, address in ((socket.AF_INET, v4), (socket.AF_INET6, v6)):
    for port in (80, 3306):
        try:
            with socket.create_connection((address, port), timeout=10) as connection:
                connection.settimeout(10)
                _, greeting = read_packet(connection)
                assert greeting.startswith(b"\x0a"), f"greeting {greeting[:32]!r}"
                connection.sendall(packet(1, struct.pack("<IIB", 0x8A00, 1 << 20, 0x21) + bytes(23)))
                context = ssl.create_default_context(cafile=os.path.join(root, "ca.crt"))
                with context.wrap_socket(connection, server_hostname="localhost") as secure:
                    secure.sendall(packet(0, b"\x03SELECT 1"))
                    _, answer = read_packet(secure)
                report(answer == b"transport-ok", f"MySQL greeting and TLS upgrade fixture {address} {port}",
                       f"answered {answer!r}")
        except Exception as error:
            report(False, f"MySQL greeting and TLS upgrade fixture {address} {port}", repr(error))
PY

check() {
  local cli="$1" endpoint="$2" token="$3" sandbox="$4" v4="$5" v6="$6" report="$7" output passes
  output="$("${cli}" --endpoint "${endpoint}" --token-file "${token}" sandbox exec "${sandbox}" -- \
    python3 -c "${check_probe}" "${v4}" "${v6}" 2>&1)" || true
  printf '%s\n' "${output}" > "${report}"
  printf '%s\n' "${output}"
  passes="$(grep -c '^PASS ' <<< "${output}" || true)"
  [[ "${passes}" == 10 ]]
}

case "${1:-}" in
  serve)
    (( $# == 6 )) || usage
    shift
    serve "$@"
    ;;
  check)
    (( $# == 8 )) || usage
    shift
    check "$@"
    ;;
  *) usage ;;
esac
