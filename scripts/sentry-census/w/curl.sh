# census: net=yes
# curl over HTTPS through the guest's proxy variables: a download checked by its content, a header
# (HEAD) request, and a fetch from PyPI under a 20 s limit; each step fails the workload (set -e).
set -euo pipefail
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
curl -fsSL --retry 3 -o "$d/gpl.txt" https://www.gnu.org/licenses/gpl-3.0.txt; grep -q 'GNU GENERAL PUBLIC LICENSE' "$d/gpl.txt"
curl -fsSIL --retry 3 -o "$d/head.txt" https://github.com/; grep -qi '^HTTP/[0-9.]* 200' "$d/head.txt"
curl -fsSL --max-time 20 -o "$d/pip.json" https://pypi.org/pypi/pip/json; python3 -c 'import json, sys; assert json.load(open(sys.argv[1]))["info"]["name"] == "pip"' "$d/pip.json"
