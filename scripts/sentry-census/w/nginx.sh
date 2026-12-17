# census: compare=output
# nginx as user 1000 (a master and two workers, sendfile on) serving static files on 127.0.0.1:22040:
# 60 files fetched over one keep-alive connection, the same files over 8 parallel connections, a
# range of a large file and a missing file; every body is checked by its MD5. Each line is a count or
# a verdict.
export LC_ALL=C
unset http_proxy https_proxy HTTP_PROXY HTTPS_PROXY
d=$(mktemp -d); pid=; trap '[ -n "$pid" ] && kill "$pid" 2>/dev/null; wait; rm -rf "$d"' EXIT
mkdir -p "$d/www" "$d/tmp" "$d/k" "$d/p"
for i in $(seq 1 60); do head -c $(( (i * i * 997) % 300000 + i )) /dev/urandom > "$d/www/f$i"; done
head -c 16777216 /dev/urandom > "$d/www/big"; (cd "$d/www" && md5sum f* big | sort) > "$d/sums"
cat > "$d/nginx.conf" <<EOF
worker_processes 2;
pid $d/nginx.pid;
error_log $d/error.log warn;
daemon off;
events { worker_connections 256; }
http {
  access_log off; sendfile on; tcp_nopush on; keepalive_requests 1000; default_type application/octet-stream;
  client_body_temp_path $d/tmp; proxy_temp_path $d/tmp; fastcgi_temp_path $d/tmp; uwsgi_temp_path $d/tmp; scgi_temp_path $d/tmp;
  server { listen 127.0.0.1:22040; root $d/www; }
}
EOF
nginx -t -q -p "$d" -c "$d/nginx.conf" -e "$d/error.log" || exit 1
nginx -p "$d" -c "$d/nginx.conf" -e "$d/error.log" & pid=$!
for _ in $(seq 100); do curl -fs -o /dev/null http://127.0.0.1:22040/f1 && break; sleep 0.1; done
args=(); pargs=(); for i in $(seq 1 60); do args+=(-o "$d/k/f$i" "http://127.0.0.1:22040/f$i"); pargs+=(-o "$d/p/f$i" "http://127.0.0.1:22040/f$i"); done
conns=$(curl -fsS -w '%{num_connects}\n' "${args[@]}" | awk '{s += $1} END {print s}'); echo "keep-alive: 60 files over $conns connection(s)"
curl -fsS -o "$d/k/big" http://127.0.0.1:22040/big; (cd "$d/k" && md5sum -c --quiet "$d/sums") && echo "keep-alive bodies: ok"
curl -fsS --parallel --parallel-max 8 "${pargs[@]}" -o "$d/p/big" http://127.0.0.1:22040/big; echo "parallel rc=$?"
(cd "$d/p" && md5sum -c --quiet "$d/sums") && echo "parallel bodies: ok"
curl -fsS -r 1000000-1999999 http://127.0.0.1:22040/big | cmp - <(tail -c +1000001 "$d/www/big" | head -c 1000000) && echo "range: ok"
echo "missing: $(curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:22040/nope)"
echo "workers: $(pgrep -c -P "$pid" nginx)"
kill -QUIT "$pid"; wait "$pid"; echo "graceful stop rc=$?"; pid=
