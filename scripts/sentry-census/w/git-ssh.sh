# git over SSH to the guest's own sshd as user 1000: a commit pushed through an ssh:// URL that names
# the user to the bare repository /srv/repo.git, which the guest makes afresh before each run; a clone
# of the same URL, checked by commit id and content; then a plain ssh command (set -e).
set -e
d=$(mktemp -d); trap 'cd /; rm -rf "$d"' EXIT; cd "$d"
export GIT_SSH_COMMAND='ssh -o BatchMode=yes'
git init -q w
cd w
git config user.email census@example.com
git config user.name census
echo one > a
git add a
git commit -qm one
git remote add origin ssh://user@localhost/srv/repo.git
git push -q origin HEAD:refs/heads/master
cd ..
git clone -q ssh://user@localhost/srv/repo.git c
git -C c log --oneline
test "$(git -C w rev-parse HEAD)" = "$(git -C c rev-parse HEAD)"
cmp w/a c/a
git -C c fsck -q
ssh -o BatchMode=yes user@localhost true
