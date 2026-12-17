# census: net=yes
# The Claude Code command line: its version, its help, then a one-word prompt with stdin /dev/null
# under a limit of 30 s whose status is ignored (with no credentials it stops at its authentication).
set -e; claude --version; claude --help >/dev/null
timeout -k 5 30 claude -p hello </dev/null || echo "prompt ended with status $?"
