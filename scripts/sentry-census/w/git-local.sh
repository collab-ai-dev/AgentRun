# census: compare=output
# git on a local repository with no network, as an agent's edit loop and a CI checkout use it: 600
# commits on two branches, a merge, a rebase of 100 commits, a cherry-pick, a stash, a worktree, a
# bisect that runs a script, an aggressive repack and gc with git's threads, fsck, a bundle and a
# clone of it, an archive and grep. Names, dates and settings are fixed (a fresh home, no system
# configuration), so every id printed is the native one. Each line is an id, a count or a marker.
export LC_ALL=C
set -e
export GIT_AUTHOR_NAME=census GIT_AUTHOR_EMAIL=census@example.com GIT_COMMITTER_NAME=census GIT_COMMITTER_EMAIL=census@example.com
export GIT_AUTHOR_DATE=2026-01-01T00:00:00Z GIT_COMMITTER_DATE=2026-01-01T00:00:00Z GIT_CONFIG_NOSYSTEM=1
h=$(mktemp -d); w=$(mktemp -d)
trap 'cd /; rm -rf "$h" "$w"' EXIT
export HOME="$h"
git config --global init.defaultBranch main
git config --global advice.detachedHead false
git config --global gc.auto 0
cd "$w"
git init -q repo
cd repo
for i in $(seq 1 400); do
  seq -f 'line %g' 1 $((i % 50 + 1)) > "f$((i % 40)).txt"
  echo "value=$i" > counter.txt
  git add -A
  git commit -q -m "commit $i"
done
git rev-parse HEAD
git checkout -q -b topic HEAD~50
for i in $(seq 1 200); do
  echo "topic $i" > "t$((i % 20)).txt"
  git add -A
  git commit -q -m "topic $i"
done
git checkout -q main
git merge -q --no-edit topic
git rev-parse HEAD
git checkout -q -b rebased topic~100
git rebase -q main~20
git rev-parse HEAD
git checkout -q -b side main~10
echo side > side.txt
git add -A
git commit -q -m side
git checkout -q main
git cherry-pick side >/dev/null
git rev-parse HEAD
echo change >> f1.txt
git stash -q
git stash list | wc -l
git stash pop -q
git diff --stat | tail -n 1
git checkout -q -- f1.txt
git worktree add -q ../wt topic~10
(cd ../wt && git rev-parse HEAD && git status --porcelain | wc -l)
git worktree remove ../wt
git bisect start HEAD HEAD~300 >/dev/null
git bisect run sh -c 'v=$(sed -n "s/^value=//p" counter.txt); [ "$v" -lt 250 ]' > ../bisect.log 2>&1 || true
grep -m 1 'is the first bad commit' ../bisect.log | cut -c 1-40
git bisect reset >/dev/null 2>&1
rm -f ../bisect.log
git -c pack.threads=4 repack -q -a -d -f --depth=50 --window=50
git count-objects -v | grep -E '^(count|packs):'
git -c pack.threads=4 gc -q --aggressive --prune=now
git count-objects -v | grep -E '^(count|packs):'
git fsck --strict --no-progress 2>&1 | grep -vc '^dangling' || true
git bundle create -q ../all.bundle --all
git bundle verify -q ../all.bundle >/dev/null 2>&1
echo bundle-ok
git clone -q ../all.bundle ../clone
git -C ../clone log --oneline | wc -l
git -C ../clone rev-parse HEAD
git archive --format=tar HEAD | tar -tf - | sort | sha256sum | cut -c 1-16
git grep -c 'line 7' HEAD -- 'f1*.txt' | sort | head -n 3
git log --format=%s --author=census | wc -l
git -c core.preloadIndex=true -c index.threads=4 status --porcelain | wc -l
git ls-files | wc -l
git rev-list --all --count
git describe --always --abbrev=12
