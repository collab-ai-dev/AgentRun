# git over SSH to the guest's own sshd as user 1000: two commits pushed to the fresh bare repository
# /srv/repo.git at localhost, then a clone of it, checked by commit id and content (set -e).
set -euo pipefail
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; cd "$d"; export GIT_SSH_COMMAND='ssh -o BatchMode=yes'
git init -q -b main a; git -C a config user.email census@example.com; git -C a config user.name census
seq 1 5000 > a/f; mkdir a/sub; head -c 262144 /dev/urandom > a/sub/blob; git -C a add -A; git -C a commit -qm one
echo 5001 >> a/f; git -C a commit -qam two; git -C a push -q localhost:/srv/repo.git main
git clone -q -b main localhost:/srv/repo.git b; test "$(git -C a rev-parse HEAD)" = "$(git -C b rev-parse HEAD)"
cmp a/f b/f; cmp a/sub/blob b/sub/blob; test "$(git -C b rev-list --count HEAD)" -eq 2; git -C b fsck -q
