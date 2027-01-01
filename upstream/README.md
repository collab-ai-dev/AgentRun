# Upstream sources

The two VMMs are carried here as squashed `git subtree`s of pinned upstream commits, each with a
series of patches; the guest kernel is carried as a patch series only (its source is a clone
outside the repository). `scripts/upstream.py` stages, checks, rewrites and tests them; the
verification script runs its check (gate `upstream-series`) and its tests (gate `upstream-tests`).

## The trees and their pins

| Tree | What it is | Pin |
|---|---|---|
| `firecracker/` | Firecracker, `https://github.com/firecracker-microvm/firecracker.git` | `main` at `c774bddb8246b64daa7cae6d09d56194a07d7851` (1.18.0-dev) |
| `cloud-hypervisor/` | Cloud Hypervisor, `https://github.com/cloud-hypervisor/cloud-hypervisor.git` | `main` at `4806dc0f9fb1679517784b5331011565fa3d5dd6` (package 55.0.0) |
| `patches/linux/` | Patches to the guest kernel (Amazon Linux) | Tag `kernel6.18-6.18.48-109.150.amzn2023`, commit `fb0c2f9564186d5d5facfbaf8ea01286b52d76d5` |

A subtree's **import** is the latest commit whose message carries `git-subtree-dir: upstream/<tree>`
(the squash commit `git subtree` writes; its `git-subtree-split:` trailer names the upstream
commit). The invariant every check holds: **each tree in the working copy is exactly its last
import plus its patch series applied in order.**

## Layout of `patches/<tree>/`

| File | Content |
|---|---|
| `series` | The patch file names in apply order, one a line; `#` starts a comment |
| `NNNN-<slug>.patch` | `git format-patch` output: a `From: AgentRun <agentrun@invalid>` header, a subject, a message saying what the change does and why, then the diff with paths relative to the tree's root (`a/src/vmm/...`), applying with `git apply -p1` in order. Numbered from 0001, contiguous, in series order |
| `tests` | The upstream-tests gate's input: one selection a line, `<package> <test filter> [cargo test option...]` (for example `vmm local_cow --features local-cow`). A non-empty series with no test listed fails: a suite that runs no test fails, and so does a selection that matches no test. A line that starts with `[aarch64]` or `[x86_64]` runs on that architecture only |
| `staged` | The first-party packages the staged build links by path, one a line (`agentrun-cow`) |

Each kernel patch's message names the tag and the commit above.

## Carry rules

- A change's logic lives in **new files**; an upstream file gets only the hook lines that call it.
- No formatter runs over an upstream file, and no patch re-wraps or reformats an upstream line:
  `check` refuses a hunk that removes an upstream line and adds it back with other whitespace, split
  over several lines, or joined with its neighbour.
- The tree keeps its own `Cargo.lock`; a patch that adds a dependency updates it.
- Patches are code: they cite no design document and no issue number of the lab.
- The VMMs link the first-party local COW engine and its closure (`agentrun-cow`,
  `agentrun-block-sys`, `agentrun-error`, `agentrun-error-macro`) **by path in a staged build**. A
  patch names such a crate by a path into `../agentrun/` from the staged tree: from
  `<dir>/firecracker/src/vmm/` it is `../../../agentrun/agentrun-cow`. The tree is therefore built
  only staged, never in place.

## Commands

```sh
python3 scripts/upstream.py stage <tree> <dir>   # stage a build (below)
python3 scripts/upstream.py check [<tree>...]    # every tree is its import plus its series
python3 scripts/upstream.py apply <tree>         # rewrite upstream/<tree> as its import plus its series
python3 scripts/upstream.py test <tree>          # the tests of the carried patches
```

**`stage <tree> <dir>`** copies `upstream/<tree>` (its working copy, ignored files left out) to
`<dir>/<tree>/` and each crate of the closure (the `staged` packages and their first-party normal
and build dependencies) to `<dir>/agentrun/<package>/`: its `src/` without the `*.test.rs` files,
beside a manifest the script writes (workspace inheritance resolved, first-party dependencies as
`path = "../<package>"`, no dev-dependencies, no tests, no lints table). Only changed files are
rewritten, so a build in `<dir>` stays incremental; files an earlier stage wrote and the tree no
longer has are removed, and nothing else (a build directory inside the staged tree survives). It
prints a SHA-256 over the staged sources and manifests. `<dir>` must be outside the repository. On a
Mac, stage inside the Linux VM onto its own disk (not onto a shared mount) and build there.

**`check`** computes each import plus its series with `git apply --cached` in a temporary index and
compares it with the working copy (read through another temporary index, ignore rules respected);
it prints each differing path. It also refuses a malformed series (unlisted, missing or misnumbered
patches), a patch without the AgentRun author, a re-wrap, a citation of a design document, a
kernel patch that does not name the pin, and a tree whose `Cargo.lock` names other dependencies of
a staged crate than the crate has, which a build with `--locked` refuses. With `AGENTRUN_KERNEL_SRC` naming a clone that holds the
kernel commit, the kernel series is also applied there in order (in a temporary index; the clone is
not touched); where that path is not on this host but `AGENTRUN_LINUX_SHELL` (below) is set, the
kernel check runs through it. Git writes nothing into a repository: objects go to a private object
directory that borrows the repository's.

**`test <tree>`** stages the tree under `$AGENTRUN_UPSTREAM_WORK` (default
`~/.cache/agentrun/upstream`) and runs each selection of `patches/<tree>/tests` with
`cargo test --locked`. Cloud Hypervisor's run as the user. Firecracker's run with upstream's `ci`
profile, one test at a time, each test binary started as root (`sudo -n`) in a new network
namespace with loopback up and IPv6 off; they need `/dev/kvm` and `/dev/net/tun`. On a host that is
not Linux with `/dev/kvm`, `test` runs itself through `AGENTRUN_LINUX_SHELL`, a command prefix
that runs a command on such a host where the repository is at the same path:

```sh
AGENTRUN_LINUX_SHELL='limactl shell agentrun --' python3 scripts/upstream.py test firecracker
```

## Changing a patch

Work in a scratch repository whose first commit is the import and whose next commits are the series:

```sh
tree=firecracker
repo=$(git rev-parse --show-toplevel)
import=$(git log -n1 --format=%H --grep="git-subtree-dir: upstream/$tree")
work=$(mktemp -d)
git archive "$import" | tar -x -C "$work"
cd "$work"
git init -q
git add -A -f        # -f: every archived file is tracked upstream, even one an ignore rule matches
git -c user.name=AgentRun -c user.email=agentrun@invalid commit -qm import
sed 's/#.*//' "$repo/upstream/patches/$tree/series" | grep . |
    sed "s|^|$repo/upstream/patches/$tree/|" | xargs git am -q
```

Change the commits (a new commit is a new patch; `git commit --fixup` and an autosquash rebase
change an existing one), each authored `AgentRun <agentrun@invalid>`, then write the series back:

```sh
rm "$repo/upstream/patches/$tree/"*.patch
git format-patch -q --zero-commit --no-signature -N -o "$repo/upstream/patches/$tree" "$(git rev-list --max-parents=0 HEAD)..HEAD"
(cd "$repo/upstream/patches/$tree" && ls *.patch > series)
cd "$repo"
python3 scripts/upstream.py apply $tree && python3 scripts/upstream.py check $tree
```

Edit `series` by hand afterwards if it carries comments. `apply` rewrites only the paths that differ.

## Moving a pin

```sh
git subtree pull --prefix=upstream/firecracker --squash \
    https://github.com/firecracker-microvm/firecracker.git <commit>
```

This writes a new squash commit (the new import, with its `git-subtree-dir` and
`git-subtree-split` trailers) and merges it into the patched tree. Then rebase the series onto the
new import (the scratch repository above, with `git am -3` and the conflicts resolved), write it
back, and run `apply`, `check` and `test`: `apply` replaces whatever the merge left with the new
import plus the rebased series. Update the pin in the table above and in the design's pin table in
the same change. A kernel pin moves by rebasing `patches/linux/` onto the new tag in a clone of the
kernel and changing the tag and commit each patch message names (and the constants of
`scripts/upstream.py`).
