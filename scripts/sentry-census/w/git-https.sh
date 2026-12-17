# census: net=yes
# git over HTTPS through the proxy, then local work in the clone. The proxy and the site fail an
# anonymous clone now and then, natively too: the shallow clone has three tries 5 s apart, and with
# GIT_TERMINAL_PROMPT=0 an answer that asks for a user fails a try at once instead of waiting.
d=$(mktemp -d) || exit 2; trap 'cd /; rm -rf "$d"' EXIT
export GIT_TERMINAL_PROMPT=0 GIT_AUTHOR_NAME=census GIT_AUTHOR_EMAIL=census@example.invalid GIT_COMMITTER_NAME=census GIT_COMMITTER_EMAIL=census@example.invalid
for i in 1 2 3; do
  git clone --quiet --depth 20 https://github.com/pallets/markupsafe.git "$d/r" && break
  rm -rf "$d/r"; [ "$i" = 3 ] && { echo "the clone failed three times"; exit 1; }; sleep 5
done
cd "$d/r" && set -e
test "$(git rev-parse --is-shallow-repository)" = true && test "$(git rev-list --count HEAD)" -ge 1
git checkout --quiet -b census && echo "census line" > census.txt && git add census.txt && git commit --quiet -m "census commit"
test "$(git log -1 --format=%s)" = "census commit" && test "$(git diff --name-only HEAD~1)" = census.txt
echo "a change" >> census.txt && git stash --quiet && test -z "$(git status --porcelain)" && git stash pop --quiet
git commit --quiet -am "census change" && git grep -q "a change" && git archive HEAD | tar -t | grep -qx census.txt
git fsck --no-progress --no-dangling && git gc --quiet && git switch --quiet - && test ! -e census.txt
echo "git over HTTPS: ok"
