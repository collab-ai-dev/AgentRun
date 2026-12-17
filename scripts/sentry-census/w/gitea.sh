# census: compare=output
# Gitea (/usr/local/bin/gitea) on SQLite as user 1000, on 127.0.0.1:22070 with its data in a private
# directory: an administrator made by the command line, a repository made through the API, a push
# over HTTP with that account (Gitea's hooks run), and an anonymous clone over HTTP; commits have
# fixed names and dates, so the ids printed are the native ones. Each line is an id, a count or a
# verdict.
export LC_ALL=C
unset http_proxy https_proxy HTTP_PROXY HTTPS_PROXY
d=$(mktemp -d); pid=; trap '[ -n "$pid" ] && kill "$pid" 2>/dev/null; wait; rm -rf "$d"' EXIT
git() { GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_TERMINAL_PROMPT=0 GIT_AUTHOR_NAME=census GIT_AUTHOR_EMAIL=census@example.com \
  GIT_AUTHOR_DATE='2026-01-01T00:00:00Z' GIT_COMMITTER_NAME=census GIT_COMMITTER_EMAIL=census@example.com GIT_COMMITTER_DATE='2026-01-01T00:00:00Z' command git "$@"; }
u=http://127.0.0.1:22070; pw=Census-pass-2026; c="$d/app.ini"
cat > "$c" <<EOF
APP_NAME = census
WORK_PATH = $d
[database]
DB_TYPE = sqlite3
PATH = $d/data/gitea.db
[server]
HTTP_ADDR = 127.0.0.1
HTTP_PORT = 22070
ROOT_URL = $u/
DISABLE_SSH = true
OFFLINE_MODE = true
APP_DATA_PATH = $d/data
[repository]
ROOT = $d/repos
[security]
INSTALL_LOCK = true
[service]
DISABLE_REGISTRATION = true
[log]
MODE = console
LEVEL = warn
EOF
g() { gitea --config "$c" --work-path "$d" "$@"; }
g migrate >"$d/migrate" 2>&1 || { tail -5 "$d/migrate"; exit 1; }
g admin user create --username census --password "$pw" --email census@example.com --admin --must-change-password=false >"$d/admin" 2>&1; echo "admin rc=$?"
g web >"$d/web" 2>&1 & pid=$!
for _ in $(seq 150); do curl -fs -o /dev/null "$u/api/healthz" && break; sleep 0.2; done
curl -fsS -u "census:$pw" -H 'Content-Type: application/json' -d '{"name": "demo", "default_branch": "main"}' "$u/api/v1/user/repos" |
  python3 -c 'import json, sys; r = json.load(sys.stdin); print("repo:", r["full_name"], "empty:", r["empty"])'
git init -q -b main "$d/w"; for i in $(seq 1 20); do seq 1 "$i" > "$d/w/f$i"; git -C "$d/w" add -A; git -C "$d/w" commit -qm "commit $i"; done
git -C "$d/w" push -q "http://census:$pw@127.0.0.1:22070/census/demo.git" main 2>"$d/push"; echo "push rc=$?"
echo "pushed head: $(git -C "$d/w" rev-parse HEAD)"
git clone -q "$u/census/demo.git" "$d/c"; echo "clone rc=$? head: $(git -C "$d/c" rev-parse HEAD) commits: $(git -C "$d/c" rev-list --count HEAD)"
diff -r -x .git "$d/w" "$d/c" && echo "clone matches: yes"
for _ in $(seq 100); do b=$(curl -fs "$u/api/v1/repos/census/demo/branches" | python3 -c 'import json, sys; print(",".join(x["name"] for x in json.load(sys.stdin)))' 2>/dev/null); [ "$b" = main ] && break; sleep 0.2; done
echo "branches: $b"; echo "raw f20 lines: $(curl -fs "$u/api/v1/repos/census/demo/raw/f20?ref=main" | wc -l)"
curl -fs "$u/api/v1/repos/census/demo/commits?sha=main&limit=1&stat=false" | python3 -c 'import json, sys; print("api head:", json.load(sys.stdin)[0]["sha"])'
kill "$pid"; wait "$pid"; pid=
