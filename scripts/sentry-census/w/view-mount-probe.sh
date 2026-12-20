# census: compare=output
# A read-only bind inside a writable tree, as the jails of bubblewrap and of Codex make one (Codex
# keeps a repository's metadata read-only inside a writable workspace), as user 1000. The probe makes
# the jail itself in unshare -U -r -m: a bind of git/hooks onto itself, remounted read-only. No route
# of the tree writes the file below the bind: its own path, a symbolic link to it, a hard link of it,
# a new open of a descriptor of it, or the path that a move of the directory above the bind gives
# it; a move beside the bind, and a rename inside another mount with no mount below the directory,
# still work. One line a check, "<label>: DONE" or "<label>: refused"; a jail that cannot be set up
# prints "no read-only bind".
t=/tmp/view-mount-probe
rm -rf "$t"
mkdir -p "$t/w/git/hooks"
echo orig > "$t/w/git/hooks/pre"
unshare -U -r -m sh -c '
cd /tmp/view-mount-probe/w || exit 1
{ mount --bind git/hooks git/hooks && mount -o remount,bind,ro git/hooks; } 2>/dev/null || { echo "no read-only bind"; exit 1; }
check() { if sh -c "$2" 2>/dev/null; then echo "$1: DONE"; else echo "$1: refused"; fi; }
check "a write below the bind" "echo evil > git/hooks/pre"
ln -s git/hooks/pre link
check "a write through a symbolic link" "echo evil > link"
check "a hard link out of the bind" "ln git/hooks/pre hard"
check "a write through a new open of a descriptor" "exec 3< git/hooks/pre && echo evil > /proc/self/fd/3"
check "a move of the directory above the bind" "mv git moved"
check "a write at the path that the move gives" "echo evil > moved/hooks/pre"
echo "the file: $(cat git/hooks/pre moved/hooks/pre 2>/dev/null)"
check "a move of a directory beside it" "mkdir other && mv other other2"
mkdir -p data/sub && mount --bind data data 2>/dev/null
check "a move of a directory inside a mount" "mv data/sub data/sub2 && test -d data/sub2"
'
rm -rf "$t"
