# census: compare=output
# Codex's sandbox on Linux, as user 1000 in its home directory: Codex's own bubblewrap (the copy
# that its npm package ships) run by `codex sandbox linux`, read-only and with --full-auto, then
# that bubblewrap run plainly in a user and a network namespace. Codex keeps its state in the
# user's ~/.codex. Every step's error output is part of the output.
B=/usr/local/lib/node_modules/@openai/codex/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap
cd "$HOME" || exit 1
echo "== id"
id
echo "== bwrap version"
"$B" --version
echo "== codex sandbox help"
codex sandbox --help 2>&1 | head -n 20
codex sandbox linux --help 2>&1 | head -n 30
echo "== codex sandbox linux echo"
timeout 60 codex sandbox linux -- /bin/echo inside-sandbox
echo "rc=$?"
echo "== codex sandbox linux write"
timeout 60 codex sandbox linux --full-auto -- /bin/sh -c \
  'echo hi > ./probe-file && cat ./probe-file; id; cat /proc/self/uid_map; ls / | head -n 3'
echo "rc=$?"
echo "== plain bwrap"
timeout 30 "$B" --unshare-user --unshare-net --die-with-parent --ro-bind / / --proc /proc --dev /dev \
  /bin/sh -c 'id; cat /proc/self/uid_map; echo plain-ok'
echo "rc=$?"
