# census: compare=output
# Envoy over HTTP/3, as user 1000: a front Envoy takes HTTP/1.1 on 127.0.0.1:22080 and sends each
# request over QUIC (UDP, which Envoy reads with GRO) to a second Envoy on UDP 127.0.0.1:22081, which
# serves it from a Python HTTP/1.1 server on 127.0.0.1:22082 (admin ports 22083 and 22084). A Python
# client sends GETs of many sizes over one keep-alive connection and over 8 parallel ones, POSTs
# that the origin echoes, a 4 MiB body and a status passed through; every body is checked by MD5,
# and the Envoys' counters say HTTP/3 carried them. Each line is a count or a verdict.
unset http_proxy https_proxy HTTP_PROXY HTTPS_PROXY
d=$(mktemp -d); pids=(); trap 'kill "${pids[@]}" 2>/dev/null; wait; rm -rf "$d"' EXIT
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 2 -subj /CN=localhost \
  -addext subjectAltName=DNS:localhost -keyout "$d/key.pem" -out "$d/cert.pem" >/dev/null 2>&1 || exit 1
cat > "$d/body.py" <<'PY'
import functools, hashlib
@functools.lru_cache(maxsize=64)
def body(n):
    return bytes((i * 7 + n) % 251 for i in range(n))
@functools.lru_cache(maxsize=64)
def digest(n):
    return hashlib.md5(body(n)).digest()
PY
cat > "$d/origin.py" <<'PY'
import hashlib, http.server, sys
from body import body
class H(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *args):
        pass
    def reply(self, code, data, extra=()):
        self.send_response(code)
        self.send_header("Content-Length", str(len(data)))
        for k, v in extra:
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(data)
    def do_GET(self):
        part = self.path.split("/")
        if part[1] in ("blob", "status"):
            self.reply(200, body(int(part[2]))) if part[1] == "blob" else self.reply(int(part[2]), b"status\n")
        else:
            self.reply(404, b"none\n")
    def do_POST(self):
        data = self.rfile.read(int(self.headers["Content-Length"]))
        self.reply(200, data, [("X-Md5", hashlib.md5(data).hexdigest())])
http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
PY
router='{"name": "envoy.filters.http.router", "typed_config": {"@type": "type.googleapis.com/envoy.extensions.filters.http.router.v3.Router"}}'
hcm='"@type": "type.googleapis.com/envoy.extensions.filters.network.http_connection_manager.v3.HttpConnectionManager"'
routes() { echo "{\"virtual_hosts\": [{\"name\": \"all\", \"domains\": [\"*\"], \"routes\": [{\"match\": {\"prefix\": \"/\"}, \"route\": {\"cluster\": \"$1\", \"timeout\": \"60s\"}}]}]}"; }
endpoint() { echo "{\"cluster_name\": \"$1\", \"endpoints\": [{\"lb_endpoints\": [{\"endpoint\": {\"address\": {\"socket_address\": {\"address\": \"127.0.0.1\", \"port_value\": $2}}}}]}]}"; }
cat > "$d/back.yaml" <<EOF
admin: {address: {socket_address: {address: 127.0.0.1, port_value: 22084}}}
static_resources:
  listeners:
  - name: quic
    address: {socket_address: {protocol: UDP, address: 127.0.0.1, port_value: 22081}}
    udp_listener_config: {quic_options: {}, downstream_socket_config: {prefer_gro: true}}
    filter_chains:
    - transport_socket:
        name: envoy.transport_sockets.quic
        typed_config:
          "@type": type.googleapis.com/envoy.extensions.transport_sockets.quic.v3.QuicDownstreamTransport
          downstream_tls_context:
            common_tls_context:
              tls_certificates: [{certificate_chain: {filename: $d/cert.pem}, private_key: {filename: $d/key.pem}}]
      filters:
      - name: envoy.filters.network.http_connection_manager
        typed_config: {$hcm, codec_type: HTTP3, stat_prefix: ingress_h3, http3_protocol_options: {}, route_config: $(routes origin), http_filters: [$router]}
  clusters:
  - {name: origin, connect_timeout: 5s, type: STATIC, load_assignment: $(endpoint origin 22082)}
EOF
cat > "$d/front.yaml" <<EOF
admin: {address: {socket_address: {address: 127.0.0.1, port_value: 22083}}}
static_resources:
  listeners:
  - name: h1
    address: {socket_address: {address: 127.0.0.1, port_value: 22080}}
    filter_chains:
    - filters:
      - name: envoy.filters.network.http_connection_manager
        typed_config: {$hcm, codec_type: HTTP1, stat_prefix: ingress_h1, route_config: $(routes back), http_filters: [$router]}
  clusters:
  - name: back
    connect_timeout: 5s
    type: STATIC
    load_assignment: $(endpoint back 22081)
    typed_extension_protocol_options:
      envoy.extensions.upstreams.http.v3.HttpProtocolOptions:
        "@type": type.googleapis.com/envoy.extensions.upstreams.http.v3.HttpProtocolOptions
        explicit_http_config: {http3_protocol_options: {}}
    transport_socket:
      name: envoy.transport_sockets.quic
      typed_config:
        "@type": type.googleapis.com/envoy.extensions.transport_sockets.quic.v3.QuicUpstreamTransport
        upstream_tls_context: {sni: localhost, common_tls_context: {validation_context: {trusted_ca: {filename: $d/cert.pem}}}}
EOF
(cd "$d" && exec python3 origin.py 22082) & pids+=($!)
for _ in $(seq 100); do curl -fs -o /dev/null http://127.0.0.1:22082/blob/1 && break; sleep 0.1; done
envoy -c "$d/back.yaml" --disable-hot-restart --concurrency 2 -l warn --log-path "$d/back.log" & pids+=($!)
envoy -c "$d/front.yaml" --disable-hot-restart --concurrency 2 -l warn --log-path "$d/front.log" & pids+=($!)
for p in 22083 22084; do for _ in $(seq 150); do [ "$(curl -s "http://127.0.0.1:$p/ready")" = LIVE ] && break; sleep 0.2; done; done
cd "$d" && python3 - <<'PY'
import concurrent.futures, hashlib, http.client, urllib.request
from body import body, digest
FRONT, SIZES = ("127.0.0.1", 22080), [0, 1, 2, 100, 1199, 1200, 1201, 1252, 1350, 1500, 4095, 4096, 8192, 16384, 65535, 65536, 100000, 262144]
def get(conn, n):
    conn.request("GET", f"/blob/{n}")
    r = conn.getresponse()
    return r.status == 200 and hashlib.md5(r.read()).digest() == digest(n)
conn = http.client.HTTPConnection(*FRONT, timeout=60)
keep = [get(conn, n) for _ in range(5) for n in SIZES]
print("keep-alive gets:", sum(keep), "of", len(keep), "ok")
posts = 0
for n in (0, 1, 1350, 65536, 262144, 1048576):
    data = body(n)[::-1]
    conn.request("POST", "/echo", body=data, headers={"Content-Type": "application/octet-stream"})
    r = conn.getresponse()
    posts += r.read() == data and r.getheader("X-Md5") == hashlib.md5(data).hexdigest()
print("posts echoed:", posts, "of 6")
conn.request("GET", "/blob/4194304")
print("4 MiB body:", hashlib.md5(conn.getresponse().read()).digest() == digest(4194304))
conn.request("GET", "/status/404")
r = conn.getresponse()
r.read()
print("status passed through:", r.status)
conn.close()
def worker(k):
    c = http.client.HTTPConnection(*FRONT, timeout=60)
    ok = sum(get(c, SIZES[(k + i) % len(SIZES)]) for i in range(25))
    c.close()
    return ok
with concurrent.futures.ThreadPoolExecutor(8) as pool:
    print("parallel gets:", sum(pool.map(worker, range(8))), "of 200 ok")
total = len(keep) + 6 + 2 + 200
def stats(port):
    text = urllib.request.urlopen(f"http://127.0.0.1:{port}/stats", timeout=10).read().decode()
    return {k: v for k, _, v in (line.partition(": ") for line in text.splitlines())}
front, back = stats(22083), stats(22084)
print("front reached the back over HTTP/3:", int(front.get("cluster.back.upstream_cx_http3_total", "0")) > 0)
print("front upstream requests equal the client's:", int(front.get("cluster.back.upstream_rq_total", "0")) == total)
print("back HTTP/3 requests equal the client's:", int(back.get("http.ingress_h3.downstream_rq_http3_total", "0")) == total)
PY
echo "client rc=$?"
