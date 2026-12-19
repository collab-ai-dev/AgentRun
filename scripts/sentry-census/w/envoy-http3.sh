# census: compare=output
# Envoy over HTTP/3, as user 1000: a front Envoy takes HTTP/1.1 on 127.0.0.1:10000 and sends each
# request over QUIC (UDP, which Envoy reads with GRO) to a second Envoy on UDP 127.0.0.1:10443,
# which serves it from Python's HTTP server on 127.0.0.1:18080 (admin ports 9901 and 9902). curl
# fetches a small file, a 2 MiB file checked by MD5, and 100 small files from 8 processes at once;
# the Envoys' counters then say that HTTP/3 carried them. The servers are jobs of this shell, their
# output in log files. The setup fails the workload (set -e); the last check sets its status.
export LC_ALL=C
set -e
d=$(mktemp -d)
trap 'kill %1 %2 %3 2>/dev/null || true; wait; rm -rf "$d"' EXIT
mkdir "$d/www"
head -c 2097152 /dev/urandom > "$d/www/blob"
echo hello > "$d/www/hello"
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 2 -subj /CN=localhost \
  -addext subjectAltName=DNS:localhost -keyout "$d/key.pem" -out "$d/cert.pem" >/dev/null 2>&1
router='{name: envoy.filters.http.router, typed_config: {"@type": type.googleapis.com/envoy.extensions.filters.http.router.v3.Router}}'
hcm='"@type": type.googleapis.com/envoy.extensions.filters.network.http_connection_manager.v3.HttpConnectionManager'
routes() { echo "{virtual_hosts: [{name: all, domains: [\"*\"], routes: [{match: {prefix: /}, route: {cluster: $1}}]}]}"; }
endpoint() { echo "{cluster_name: $1, endpoints: [{lb_endpoints: [{endpoint: {address: {socket_address: {address: 127.0.0.1, port_value: $2}}}}]}]}"; }
cat > "$d/back.yaml" <<EOF
admin: {address: {socket_address: {address: 127.0.0.1, port_value: 9902}}}
static_resources:
  listeners:
  - name: quic
    address: {socket_address: {protocol: UDP, address: 127.0.0.1, port_value: 10443}}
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
        typed_config: {$hcm, codec_type: HTTP3, stat_prefix: back, http3_protocol_options: {}, route_config: $(routes origin), http_filters: [$router]}
  clusters:
  - {name: origin, type: STATIC, load_assignment: $(endpoint origin 18080)}
EOF
cat > "$d/front.yaml" <<EOF
admin: {address: {socket_address: {address: 127.0.0.1, port_value: 9901}}}
static_resources:
  listeners:
  - name: h1
    address: {socket_address: {address: 127.0.0.1, port_value: 10000}}
    filter_chains:
    - filters:
      - name: envoy.filters.network.http_connection_manager
        typed_config: {$hcm, stat_prefix: front, route_config: $(routes h3), http_filters: [$router]}
  clusters:
  - name: h3
    type: STATIC
    load_assignment: $(endpoint h3 10443)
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
(cd "$d/www" && exec python3 -m http.server 18080 --bind 127.0.0.1) > "$d/origin.log" 2>&1 &
envoy -c "$d/back.yaml" --disable-hot-restart --concurrency 2 -l warn > "$d/back.log" 2>&1 &
envoy -c "$d/front.yaml" --disable-hot-restart --concurrency 2 -l warn > "$d/front.log" 2>&1 &
front=http://127.0.0.1:10000
up=no
for _ in $(seq 1 240); do
  if curl -fs -o /dev/null "$front/hello"; then up=yes; break; fi
  sleep 0.5
done
if [ "$up" != yes ]; then
  echo "envoy never answered"
  tail -n 20 "$d/origin.log" "$d/back.log" "$d/front.log"
  exit 1
fi
curl -fsS "$front/hello"
[ "$(curl -fsS "$front/blob" | md5sum)" = "$(md5sum < "$d/www/blob")" ] && echo blob-ok
seq 1 100 | xargs -P 8 -I{} curl -s -o /dev/null -w '%{http_code}\n' "$front/hello" | sort | uniq -c
counter() { curl -s "http://127.0.0.1:$1/stats" | awk -F': ' -v k="$2" '$1 == k { print $2 }'; }
v=$(counter 9901 cluster.h3.upstream_cx_http3_total)
[ "${v:-0}" -gt 0 ] && echo front-sent-over-http3
v=$(counter 9902 http.back.downstream_cx_http3_total)
[ "${v:-0}" -gt 0 ] && echo back-served-http3
v=$(counter 9902 http.back.downstream_rq_2xx)
[ "${v:-0}" -ge 102 ] && echo back-answered-all
