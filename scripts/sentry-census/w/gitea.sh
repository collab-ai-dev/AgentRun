# census: compare=output
# Gitea (/usr/local/bin/gitea) on SQLite as user 1000, on 127.0.0.1:3001 with its data in a private
# directory: an administrator made by the command line, a repository made through the API, a push of
# a 50-file commit over HTTP with that account (Gitea's hooks run), an anonymous clone over HTTP and
# the refs that ls-remote lists. The server is the shell's own job, so the trap's kill ends it.
set -e
unset http_proxy https_proxy HTTP_PROXY HTTPS_PROXY
d=$(mktemp -d)
trap 'kill %1 2>/dev/null; wait; cd /; rm -rf "$d"' EXIT
ini=$d/custom/conf/app.ini
mkdir -p "$d/custom/conf"
cat > "$ini" <<INI
APP_NAME = census
RUN_MODE = prod
WORK_PATH = $d

[database]
DB_TYPE = sqlite3
PATH = $d/gitea.db

[server]
HTTP_ADDR = 127.0.0.1
HTTP_PORT = 3001
ROOT_URL = http://127.0.0.1:3001/
DISABLE_SSH = true
OFFLINE_MODE = true

[repository]
ROOT = $d/repos

[security]
INSTALL_LOCK = true

[service]
DISABLE_REGISTRATION = true

[log]
MODE = file
ROOT_PATH = $d/log
INI
gitea --work-path "$d" --custom-path "$d/custom" --config "$ini" migrate >/dev/null 2>&1
gitea --work-path "$d" --custom-path "$d/custom" --config "$ini" admin user create --username census \
  --password census-pass-1 --email census@example.com --admin --must-change-password=false >/dev/null
gitea --work-path "$d" --custom-path "$d/custom" --config "$ini" web >"$d/web.log" 2>&1 &
up=no
for _ in $(seq 1 240); do
  if curl -fs -o /dev/null http://127.0.0.1:3001/api/healthz; then up=yes; break; fi
  sleep 0.5
done
if [ "$up" != yes ]; then
  echo "gitea never answered"
  tail -n 30 "$d/web.log" "$d"/log/* 2>/dev/null || true
  exit 1
fi
curl -fsS -u census:census-pass-1 -H 'Content-Type: application/json' -d '{"name": "r", "auto_init": false}' \
  http://127.0.0.1:3001/api/v1/user/repos | python3 -c 'import json, sys; print(json.load(sys.stdin)["full_name"])'
cd "$d"
git init -q w
cd w
git config user.email census@example.com
git config user.name census
for i in $(seq 1 50); do echo "line $i" > "f$i"; done
git add -A
git commit -qm one
git push -q http://census:census-pass-1@127.0.0.1:3001/census/r.git HEAD:refs/heads/main 2>&1 | grep -v '^remote:' || true
git clone -q http://127.0.0.1:3001/census/r.git "$d/c"
ls "$d/c" | wc -l
git ls-remote http://127.0.0.1:3001/census/r.git | cut -f 2
