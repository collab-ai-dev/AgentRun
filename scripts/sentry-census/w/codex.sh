# census: net=yes
# The Codex command line: its version, its help, then a one-word prompt of codex exec outside a git
# repository (a fresh directory) with stdin /dev/null under 30 s, its status ignored (no credentials).
set -e; d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; cd "$d"; codex --version; codex --help >/dev/null
timeout -k 5 30 codex exec --skip-git-repo-check hello </dev/null || echo "prompt ended with status $?"
