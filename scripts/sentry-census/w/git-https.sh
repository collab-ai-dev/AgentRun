# census: net=yes
# git over HTTPS through the proxy, then local work in the clone. The proxy and the site fail an
# anonymous clone now and then, natively too: the shallow clone has three tries 5 s apart, and with
# GIT_TERMINAL_PROMPT=0 an answer that asks for a user fails a try at once instead of waiting. Then a
# commit, its diff stat, a topic branch rebased onto master, the stash list and gc (set -e).
set -e
d=$(mktemp -d); trap 'cd /; rm -rf "$d"' EXIT; cd "$d"
export GIT_TERMINAL_PROMPT=0
for i in 1 2 3; do
  if git clone -q --depth 20 https://github.com/octocat/Hello-World.git hw; then break; fi
  rm -rf hw
  if [ "$i" = 3 ]; then echo "the clone failed three times"; exit 1; fi
  sleep 5
done
cd hw
git log --oneline | head -n 3
git status --short
git config user.email census@example.com
git config user.name census
echo change >> README
git add README
git commit -qm change
git diff HEAD~1 --stat
git branch topic
git switch -q topic
git rebase -q master
git stash list
git gc -q
