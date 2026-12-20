# census: compare=output
# nginx as user 1000, a master and two workers with sendfile on, serving static files on 127.0.0.1:8081:
# 100 pages over one keep-alive connection, the same pages to 100 client processes 8 at a time, a large
# file checked by its MD5, and a range of it. Each line is a count or a verdict.
export LC_ALL=C
set -e
d=$(mktemp -d)
mkdir "$d/www" "$d/tmp" "$d/logs"
head -c 4194304 /dev/urandom > "$d/www/big"
for i in $(seq 1 100); do echo "page $i" > "$d/www/p$i.html"; done
cat > "$d/nginx.conf" <<EOF
daemon off;
worker_processes 2;
pid $d/nginx.pid;
error_log $d/logs/error.log;
events { worker_connections 256; }
http {
  access_log off;
  sendfile on;
  tcp_nopush on;
  keepalive_requests 1000;
  client_body_temp_path $d/tmp/body;
  proxy_temp_path $d/tmp/proxy;
  fastcgi_temp_path $d/tmp/fastcgi;
  uwsgi_temp_path $d/tmp/uwsgi;
  scgi_temp_path $d/tmp/scgi;
  server { listen 127.0.0.1:8081; root $d/www; }
}
EOF
nginx -e "$d/logs/error.log" -c "$d/nginx.conf" -p "$d" &
trap 'nginx -e "$d/logs/error.log" -c "$d/nginx.conf" -p "$d" -s quit; wait; rm -rf "$d"' EXIT
for _ in $(seq 100); do curl -s -o /dev/null http://127.0.0.1:8081/p1.html && break; sleep 0.1; done
urls=()
for i in $(seq 1 100); do urls+=("http://127.0.0.1:8081/p$i.html"); done
curl -s "${urls[@]}" | wc -l
seq 1 100 | xargs -P 8 -I{} curl -s -o /dev/null -w '%{http_code}\n' 'http://127.0.0.1:8081/p{}.html' | sort | uniq -c
[ "$(curl -s http://127.0.0.1:8081/big | md5sum)" = "$(md5sum < "$d/www/big")" ] && echo big-ok
curl -s -r 1000-1999 http://127.0.0.1:8081/big | wc -c
