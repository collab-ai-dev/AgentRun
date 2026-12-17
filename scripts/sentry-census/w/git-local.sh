# census: compare=output
# git on a local repository with no network, as an agent's edit loop and a CI checkout use it: 600
# commits on two branches, a merge, a rebase, a cherry-pick, a stash, worktrees, a bisect that runs a
# script, a repack and gc with git's threads, fsck, a bundle and a clone of it, an archive and grep.
# Names, dates and settings are fixed (no user or system configuration), so every id printed is the
# native one. Each line is an id, a count or a verdict.
export LC_ALL=C GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_AUTHOR_NAME=census GIT_COMMITTER_NAME=census
export GIT_AUTHOR_EMAIL=census@example.com GIT_COMMITTER_EMAIL=census@example.com
export GIT_AUTHOR_DATE='2026-01-01T00:00:00Z' GIT_COMMITTER_DATE='2026-01-01T00:00:00Z'
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; cd "$d" || exit 1
git init -q -b main r && cd r || exit 1
commit() { printf '%s\n' "$2" >> "$1"; git add -A && git commit -q -m "$3" || exit 1; }
for i in $(seq 1 400); do commit "f$((i % 20)).txt" "main $i" "main $i"; done
git branch topic main~200 && git switch -q topic
for i in $(seq 1 200); do commit "t$((i % 10)).txt" "topic $i" "topic $i"; done
git switch -q main && git merge -q --no-ff -m "merge topic" topic && echo "merge: $(git rev-parse HEAD)"
echo "commits: $(git rev-list --count main) merges: $(git rev-list --merges --count main)"
git switch -q -c feature main~30 && for i in 1 2 3; do commit "feature.txt" "feature $i" "feature $i"; done
git rebase -q main && echo "rebase: $(git rev-parse HEAD) on main: $(git merge-base --is-ancestor main HEAD && echo yes)"
git switch -q -c pick main~5 && git cherry-pick feature~2 >/dev/null && echo "cherry-pick: $(git rev-parse HEAD)"
echo "pending" >> f1.txt && git stash -q && echo "stash: $(git stash list | wc -l) clean: $(git status --porcelain | wc -l)"
git stash pop -q && echo "popped: $(git diff --stat | tail -1)" && git checkout -q -- f1.txt
git worktree add -q ../wt topic && echo "worktree: $(git -C ../wt rev-parse HEAD) $(git worktree list --porcelain | grep -c '^worktree ')"
echo "in a worktree" > ../wt/w.txt && git -C ../wt switch -q -c wt-branch && git -C ../wt add w.txt && git -C ../wt commit -q -m "worktree commit"
git worktree remove --force ../wt && echo "worktrees after remove: $(git worktree list | wc -l) branch: $(git rev-parse wt-branch)"
git bisect start main main~399 >/dev/null
git bisect run sh -c '! grep -qx "main 321" f1.txt' > ../bisect 2>&1; echo "bisect run rc=$?"
grep -m1 'is the first bad commit' ../bisect; git bisect reset >/dev/null 2>&1; echo "after reset: $(git branch --show-current)"
git -c pack.threads=4 repack -a -d -q && git -c pack.threads=4 gc -q --prune=now && git count-objects -v | grep -E '^(count|in-pack|garbage):'
git fsck --strict --no-dangling --no-progress && echo "fsck: ok"
git bundle create -q ../all.bundle --all && git bundle verify -q ../all.bundle && git bundle list-heads ../all.bundle | sort
git -c checkout.workers=4 clone -q ../all.bundle ../c && echo "clone: $(git -C ../c rev-parse HEAD) files: $(git -C ../c ls-files | wc -l)"
echo "archive: $(git archive --format=tar main | md5sum | cut -c1-32) entries: $(git archive --format=tar main | tar -tf - | wc -l)"
echo "grep: $(git -c grep.threads=4 grep -c '^main 3[0-9][0-9]$' main | sort | tr '\n' ' ')"
echo "log: $(git log --oneline main -- t3.txt | wc -l) blame: $(git blame -s f7.txt | wc -l) shortlog: $(git shortlog -sn main | tr -s ' \t' ' ')"
