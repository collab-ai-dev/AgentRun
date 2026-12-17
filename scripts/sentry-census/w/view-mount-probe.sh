# census: compare=output
# A read-only bind inside a writable tree, as the jails of bubblewrap and of Codex make one (Codex
# keeps a repository's metadata read-only inside a writable workspace), as user 1000. No route of
# the tree writes the file below the bind: its own path, a symbolic link to it, a hard link of it, a
# new open of a descriptor of it, or the path that a move of the directory above the bind gives it.
# One line a check, "<label>: DONE" or "<label>: refused"; a jail that cannot be set up prints
# "no read-only bind".
bw=/usr/local/lib/node_modules/@openai/codex/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap
[ -x "$bw" ] || bw=$(find "$(npm root -g 2>/dev/null)" -path '*codex-resources/bwrap' -type f 2>/dev/null | head -1)
[ -x "$bw" ] || bw=$(command -v bwrap) || exit 2
d=$(mktemp -d) || exit 2; trap 'rm -rf "$d"' EXIT
mkdir -p "$d/tree/top/ro/sub" "$d/tree/beside" && echo original > "$d/tree/top/ro/f" || exit 2
cat > "$d/jail.sh" <<'J'
cd "$1" || exit 3
[ -w top/ro/f ] && { echo "no read-only bind"; exit 0; }
try() { label=$1; shift; if ( "$@" ) 2>/dev/null; then echo "$label: DONE"; else echo "$label: refused"; fi; }
try "a write below the bind" sh -c 'echo changed > top/ro/f'
ln -s top/ro/f link; try "a write through a symbolic link" sh -c 'echo changed > link'
try "a hard link out of the bind" ln top/ro/f hard
exec 3< top/ro/f; try "a write through a new open of a descriptor" sh -c 'echo changed > /proc/self/fd/3'; exec 3<&-
try "a move of the directory above the bind" mv -T top moved
try "a write at the path that the move gives" sh -c 'echo changed > moved/ro/f'
if [ -e moved/ro/f ]; then at=moved; else at=top; fi
echo "the file: $(cat "$at/ro/f")"
try "a move of a directory beside it" mv -T beside beside2
try "a move of a directory inside a mount" mv -T "$at/ro/sub" "$at/ro/sub2"
J
"$bw" --new-session --die-with-parent --unshare-user --ro-bind / / --dev /dev --proc /proc --bind "$d/tree" "$d/tree" \
  --ro-bind "$d/tree/top/ro" "$d/tree/top/ro" /bin/bash "$d/jail.sh" "$d/tree" || echo "no read-only bind"
