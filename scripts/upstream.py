#!/usr/bin/env python3
"""The upstream trees: stage a build, check the series, rewrite a tree, run the carried tests.

Usage:
    python3 scripts/upstream.py stage <tree> <dir>
    python3 scripts/upstream.py check [<tree>...]
    python3 scripts/upstream.py apply <tree>
    python3 scripts/upstream.py test <tree>

Trees: `firecracker` and `cloud-hypervisor` are squashed subtrees under upstream/; `linux` is a
patch series against the pinned guest kernel, whose source lives outside the repository.

stage  copies upstream/<tree> to <dir>/<tree>/ and each crate of the staged closure (the packages
       named in upstream/patches/<tree>/staged and their first-party normal and build
       dependencies) to <dir>/agentrun/<package>/, beside a standalone manifest written here. Only
       changed files are rewritten, so a staged build stays incremental.
check  each subtree is its last import plus its series applied in order; no patch re-wraps or
       reformats an upstream line or cites a design document; each kernel patch names the pinned
       tag and commit and, when AGENTRUN_KERNEL_SRC names a clone holding that commit, the kernel
       series applies there in order.
apply  rewrites upstream/<tree> as its last import plus its series (changed paths only).
test   the tests listed in upstream/patches/<tree>/tests, in a staged build; Firecracker's run as
       root in a network namespace with IPv6 off, one test at a time. Off a Linux host with
       /dev/kvm it runs itself through AGENTRUN_LINUX_SHELL (a command prefix that runs a command
       on such a host, where this repository is at the same path).

Git writes nothing into a repository here: every index is temporary and every object goes to a
private object directory that borrows the repository's objects as an alternate.

Standard library only.
"""

import argparse
import hashlib
import json
import os
import platform
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
UPSTREAM = os.path.join(ROOT, "upstream")
PATCHES = os.path.join(UPSTREAM, "patches")
TREES = ("firecracker", "cloud-hypervisor")
KERNEL = "linux"
KERNEL_TAG = "kernel6.18-6.18.48-109.150.amzn2023"
KERNEL_COMMIT = "fb0c2f9564186d5d5facfbaf8ea01286b52d76d5"
PATCH_AUTHOR = "AgentRun <agentrun@invalid>"
STAGE_MARK = "# Staged by scripts/upstream.py"
ENV = dict(os.environ, LC_ALL="C")
for _name in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES"):
    ENV.pop(_name, None)


class UpstreamError(Exception):
    pass


def rel(path):
    return os.path.relpath(path, ROOT).replace(os.sep, "/")


def say(text=""):
    print(text, flush=True)


# ---------------------------------------------------------------- git that writes nothing


class Git:
    """Git over a repository that writes nothing into it.

    Indexes are files in a private directory, and objects (blobs from `add` and `apply`, trees from
    `write-tree`) go to a private object directory that has the repository's own as an alternate.
    """

    def __init__(self, repo=ROOT):
        self.repo = repo
        self.scratch = tempfile.mkdtemp(prefix="agentrun-upstream-")
        self.env = dict(ENV)
        objects = self("rev-parse", "--path-format=absolute", "--git-path", "objects").strip()
        own = os.path.join(self.scratch, "objects")
        os.makedirs(own)
        self.env = dict(ENV, GIT_OBJECT_DIRECTORY=own, GIT_ALTERNATE_OBJECT_DIRECTORIES=objects)
        self._indexes = 0

    def __enter__(self):
        return self

    def __exit__(self, *_exc):
        shutil.rmtree(self.scratch, ignore_errors=True)

    def index(self):
        """A fresh, empty temporary index."""
        self._indexes += 1
        return os.path.join(self.scratch, f"{self._indexes}.index")

    def run(self, *args, index=None, stdin=None, check=True, literal=False):
        env = dict(self.env)
        if index is not None:
            env["GIT_INDEX_FILE"] = index
        if literal:
            env["GIT_LITERAL_PATHSPECS"] = "1"
        cmd = [
            "git",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
            "-c",
            f"safe.directory={self.repo}",
            "-c",
            "apply.whitespace=nowarn",
        ] + list(args)
        result = subprocess.run(
            cmd,
            cwd=self.repo,
            env=env,
            input=stdin.encode() if isinstance(stdin, str) else stdin,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        if check and result.returncode != 0:
            raise UpstreamError(
                f"`git {' '.join(args)}` exited {result.returncode}: "
                + result.stderr.decode(errors="replace").strip()
            )
        return result

    def __call__(self, *args, **kwargs):
        return self.run(*args, **kwargs).stdout.decode(errors="surrogateescape")

    def blob(self, spec):
        """The bytes of a blob, or None when it does not exist."""
        result = self.run("cat-file", "blob", spec, check=False)
        return result.stdout if result.returncode == 0 else None

    def empty_tree(self):
        return self("mktree", stdin="").strip()


# ---------------------------------------------------------------- the series and its files


def read_list(path):
    """The entries of a list file: `#` starts a comment; blank lines are skipped."""
    out = []
    with open(path, encoding="utf-8") as handle:
        for number, line in enumerate(handle, 1):
            line = line.split("#", 1)[0].strip()
            if line:
                out.append((number, line))
    return out


def patch_dir(tree):
    return os.path.join(PATCHES, tree)


PATCH_NAME = re.compile(r"(\d{4})-[A-Za-z0-9][A-Za-z0-9._-]*\.patch")


def series(tree):
    """The paths of a tree's patches in apply order; a series that does not exist yet is empty."""
    directory = patch_dir(tree)
    path = os.path.join(directory, "series")
    present = sorted(f for f in os.listdir(directory) if f.endswith(".patch")) if os.path.isdir(directory) else []
    if not os.path.exists(path):
        if present:
            raise UpstreamError(f"{rel(directory)} holds patches but no series file")
        return []
    names = [name for _, name in read_list(path)]
    problems = []
    for position, name in enumerate(names, 1):
        match = PATCH_NAME.fullmatch(name)
        if not match:
            problems.append(f"{name} is not named NNNN-<slug>.patch")
        elif int(match.group(1)) != position:
            problems.append(f"{name} is entry {position}: patches number from 0001, contiguous, in apply order")
        if not os.path.isfile(os.path.join(directory, name)):
            problems.append(f"{name} is listed but missing")
    for name in sorted({n for n in names if names.count(n) > 1}):
        problems.append(f"{name} is listed twice")
    for name in sorted(set(present) - set(names)):
        problems.append(f"{name} is not listed")
    if problems:
        raise UpstreamError(f"{rel(path)}: " + "; ".join(problems))
    return [os.path.join(directory, name) for name in names]


ARCHITECTURES = ("aarch64", "x86_64")


def test_selections(tree):
    """The lines of upstream/patches/<tree>/tests that this machine runs: (package, filter, extra
    cargo test options). A line that starts with `[<architecture>]` runs on that one only."""
    path = os.path.join(patch_dir(tree), "tests")
    if not os.path.exists(path):
        return []
    out = []
    for number, line in read_list(path):
        words = shlex.split(line)
        only = re.fullmatch(r"\[(\w+)\]", words[0])
        if only:
            if only.group(1) not in ARCHITECTURES:
                raise UpstreamError(f"{rel(path)}:{number}: {words[0]} names none of {', '.join(ARCHITECTURES)}")
            words = words[1:]
        if len(words) < 2:
            raise UpstreamError(
                f"{rel(path)}:{number}: a line is `[<architecture>] <package> <test filter> [cargo test option...]`, "
                "the architecture optional"
            )
        if only and only.group(1) != platform.machine().replace("arm64", "aarch64"):
            continue
        out.append((words[0], words[1], words[2:]))
    return out


def selection_problems(tree, patches, selections):
    """A suite that runs no test fails: a carried series must list its tests."""
    if patches and not selections:
        return [
            f"upstream/patches/{tree}/tests lists no test for a series of {len(patches)} patches "
            "(a suite that runs no test fails)"
        ]
    return []


# ---------------------------------------------------------------- reading a patch


class FilePatch:
    def __init__(self):
        self.old = None
        self.new = None
        self.hunks = []  # (header, [(op, text)])


HUNK = re.compile(r"^@@ -\d+(?:,(\d+))? \+\d+(?:,(\d+))? @@")


def patch_path(field):
    field = field.split("\t", 1)[0]
    if field == "/dev/null":
        return None
    if field.startswith('"'):
        field = json.loads(field)
    return field.split("/", 1)[1] if "/" in field else field


def parse_patch(text):
    """The message (above the `---` of `git format-patch`), the header and the file patches."""
    head, _, _ = text.partition("\ndiff --git ")
    header, _, message = head.partition("\n\n")
    message = re.split(r"(?m)^---$", message, maxsplit=1)[0]
    files, current = [], None
    lines = text.split("\n")
    i = 0
    while i < len(lines):
        line = lines[i]
        if line.startswith("diff --git "):
            current = FilePatch()
            files.append(current)
        elif current is not None and line.startswith("--- ") and not current.hunks:
            current.old = patch_path(line[4:])
        elif current is not None and line.startswith("+++ ") and not current.hunks:
            current.new = patch_path(line[4:])
        elif current is not None and HUNK.match(line):
            match = HUNK.match(line)
            old_left = int(match.group(1)) if match.group(1) is not None else 1
            new_left = int(match.group(2)) if match.group(2) is not None else 1
            body = []
            i += 1
            while (old_left > 0 or new_left > 0) and i < len(lines):
                row = lines[i]
                op, content = row[:1], row[1:]
                if op == "\\":
                    pass
                elif op == " " or row == "":
                    body.append((" ", content))
                    old_left -= 1
                    new_left -= 1
                elif op == "-":
                    body.append(("-", content))
                    old_left -= 1
                elif op == "+":
                    body.append(("+", content))
                    new_left -= 1
                else:
                    raise UpstreamError(f"malformed hunk under {line!r}: {row!r}")
                i += 1
            current.hunks.append((line, body))
            continue
        i += 1
    return message, header, files


def squeeze(text):
    """A line with all its whitespace removed: what a re-wrap or a reformat keeps."""
    return "".join(text.split())


def _runs(body, op, keep):
    """Runs of adjacent lines of one kind in a hunk body, as lists of texts."""
    runs, run = [], []
    for kind, text in body:
        if kind == op and keep(text):
            run.append(text)
        else:
            if run:
                runs.append(run)
            run = []
    if run:
        runs.append(run)
    return runs


def _joined(runs, targets):
    """(joined text, target) for each run of two or more lines whose squeezed join is a target."""
    if not targets:
        return []
    longest = max(len(t) for t in targets)
    hits = []
    for run in runs:
        for start in range(len(run)):
            joined = ""
            for end in range(start, len(run)):
                part = squeeze(run[end])
                if not part:
                    break
                joined += part
                if len(joined) > longest:
                    break
                if end > start and joined in targets:
                    hits.append((run[start : end + 1], targets[joined]))
    return hits


def rewrap_problems(name, files, is_upstream):
    """Hunks that remove an upstream line and add it back re-wrapped or reformatted.

    A removed upstream line whose squeezed text reappears among the hunk's added lines with
    different whitespace, or split across adjacent added lines; or adjacent removed upstream lines
    that reappear joined into one added line.
    """
    bad = []
    for patch in files:
        if patch.old is None:
            continue
        for header, body in patch.hunks:

            def upstream_line(text, path=patch.old):
                return bool(squeeze(text)) and is_upstream(path, text)

            removed = [text for kind, text in body if kind == "-" and upstream_line(text)]
            if not removed:
                continue
            added = [text for kind, text in body if kind == "+"]
            added_by_squeeze = {}
            for text in added:
                added_by_squeeze.setdefault(squeeze(text), []).append(text)
            where = f"{name}: {patch.old}: {header.split('@@')[1].strip()}"
            for text in removed:
                if any(other != text for other in added_by_squeeze.get(squeeze(text), ())):
                    bad.append(f"{where}: reformats the upstream line {text.strip()!r}")
            split = _joined(_runs(body, "+", lambda t: True), {squeeze(t): t for t in removed})
            for _parts, text in split:
                bad.append(f"{where}: re-wraps the upstream line {text.strip()!r} over several lines")
            joined = _joined(
                _runs(body, "-", upstream_line), {squeeze(t): t for t in added if squeeze(t)}
            )
            for parts, _text in joined:
                bad.append(f"{where}: joins the upstream lines {[p.strip() for p in parts]!r} into one")
    return bad


def rewrap_problems_of_text(text, name="planted.patch"):
    """The re-wrap check over one patch's text, every removed line taken as upstream."""
    _message, _header, files = parse_patch(text)
    return rewrap_problems(name, files, lambda _path, _line: True)


def header_problems(name, header):
    bad = []
    if not re.search(r"(?m)^From: " + re.escape(PATCH_AUTHOR) + r"$", header):
        bad.append(f"{name}: the author is not {PATCH_AUTHOR} (`git format-patch` output expected)")
    if not re.search(r"(?m)^Subject: \S", header):
        bad.append(f"{name}: no Subject line (`git format-patch` output expected)")
    return bad


def kernel_message_problems(text, name="planted.patch"):
    """A kernel patch's message names the pinned tag and commit."""
    message, _header, _files = parse_patch(text)
    bad = []
    if KERNEL_TAG not in message:
        bad.append(f"{name}: the message does not name the tag {KERNEL_TAG}")
    if KERNEL_COMMIT not in message:
        bad.append(f"{name}: the message does not name the commit {KERNEL_COMMIT}")
    return bad


def citation_problems(name, message, files):
    """No design document cited by a patch's message or its added lines."""
    sys.dont_write_bytecode = True
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import verify  # the one definition of what a citation looks like

    texts = [message] + ["\n".join(t for kind, t in body if kind == "+") for p in files for _h, body in p.hunks]
    bad = []
    for text in texts:
        for line in text.split("\n"):
            for pattern in verify.DOC_PATTERNS:
                match = pattern.search(line)
                if match:
                    bad.append(f"{name}: cites a design document ({match.group(0)!r})")
    return bad


class SeriesLines:
    """Which removed lines are upstream lines: those of the base, not those an earlier patch added.

    `base(path)` returns the base's lines of a file (a set), or None when the base is not at hand;
    without it, a line counts as upstream unless an earlier patch created its file or added it.
    """

    def __init__(self, base):
        self.base = base
        self.cache = {}
        self.created = set()
        self.added = {}

    def __call__(self, path, line):
        if path in self.created:
            return False
        if path not in self.cache:
            self.cache[path] = self.base(path)
        lines = self.cache[path]
        if lines is not None:
            return line in lines
        return line not in self.added.get(path, ())

    def record(self, files):
        for patch in files:
            if patch.new is None:
                continue
            if patch.old is None:
                self.created.add(patch.new)
            self.added.setdefault(patch.new, set()).update(t for _h, b in patch.hunks for k, t in b if k == "+")


def lines_of(data):
    return None if data is None else set(data.decode(errors="surrogateescape").split("\n"))


# ---------------------------------------------------------------- imports and trees


def import_of(git, tree):
    """The last import of upstream/<tree>: the latest commit naming it as its subtree directory."""
    trailer = f"git-subtree-dir: upstream/{tree}"
    out = git("log", "--topo-order", "--format=%H%x00%B%x01", "-F", f"--grep={trailer}", "HEAD")
    for record in out.split("\x01"):
        sha, _, body = record.strip("\n").partition("\x00")
        if any(line.strip() == trailer for line in body.splitlines()):
            split = re.search(r"(?m)^git-subtree-split: *([0-9a-f]+)", body)
            return sha.strip(), split.group(1) if split else None
    shallow = git("rev-parse", "--is-shallow-repository").strip() == "true"
    raise UpstreamError(
        f"no commit carries `{trailer}`"
        + (" (this clone is shallow: fetch the whole history)" if shallow else "")
    )


def expected_tree(git, tree, commit, patches):
    """The tree of the import with the series applied in order."""
    index = git.index()
    git("read-tree", f"{commit}^{{tree}}", index=index)
    for patch in patches:
        result = git.run("apply", "--cached", "-p1", patch, index=index, check=False)
        if result.returncode != 0:
            raise UpstreamError(
                f"{rel(patch)} does not apply to the import of upstream/{tree} plus the patches before it: "
                + result.stderr.decode(errors="replace").strip()
            )
    return git("write-tree", index=index).strip()


def working_tree(git, tree, expected=None):
    """The tree of the working copy of upstream/<tree>, as `git add -A` sees it.

    Ignored files are left out, except a path the expected tree has (an upstream file an ignore
    rule matches, such as a lock file).
    """
    prefix = f"upstream/{tree}"
    if not os.path.isdir(os.path.join(ROOT, prefix)):
        return git.empty_tree()
    index = git.index()
    git("add", "-A", "--", prefix, index=index, literal=True)
    if expected is not None:
        want = {p for p in git("ls-tree", "-r", "-z", "--name-only", expected).split("\0") if p}
        have = {p[len(prefix) + 1 :] for p in git("ls-files", "-z", "--", prefix, index=index).split("\0") if p}
        missing = [f"{prefix}/{p}" for p in sorted(want - have) if os.path.lexists(os.path.join(ROOT, prefix, p))]
        if missing:
            git(
                "add",
                "-f",
                "--pathspec-from-file=-",
                "--pathspec-file-nul",
                index=index,
                stdin="\0".join(missing),
                literal=True,
            )
    if not git("ls-files", "--", prefix, index=index, literal=True).strip():
        return git.empty_tree()
    return git("write-tree", f"--prefix={prefix}/", index=index).strip()


STATUS = {
    "A": "is in the working copy but not in its import plus series",
    "D": "is in its import plus series but not in the working copy",
    "M": "differs from its import plus series",
    "T": "changed type from its import plus series",
}


def tree_differences(git, expected, actual, prefix=""):
    out = git("diff-tree", "-r", "-z", "--no-renames", "--name-status", expected, actual)
    fields = [f for f in out.split("\0") if f]
    return [f"{prefix}{path}: {STATUS.get(status[0], status)}" for status, path in zip(fields[::2], fields[1::2])]


# ---------------------------------------------------------------- check


def check_tree(git, tree):
    """Problems of one subtree: its series, its patches and its working copy."""
    patches = series(tree)
    commit, split = import_of(git, tree)
    base = SeriesLines(lambda path: lines_of(git.blob(f"{commit}:{path}")))
    bad = patch_problems(tree, patches, base) + lock_problems(tree)
    expected = expected_tree(git, tree, commit, patches)
    actual = working_tree(git, tree, expected)
    if expected != actual:
        bad += tree_differences(git, expected, actual, prefix=f"upstream/{tree}/")
    if not bad:
        say(f"ok   upstream/{tree}: import {commit[:12]} (upstream {(split or '?')[:12]}) plus {len(patches)} patches")
    return bad


def patch_problems(tree, patches, base, kernel=False):
    bad = []
    for path in patches:
        name = f"upstream/patches/{tree}/{os.path.basename(path)}"
        with open(path, encoding="utf-8", errors="surrogateescape") as handle:
            text = handle.read()
        message, header, files = parse_patch(text)
        if not files:
            bad.append(f"{name}: holds no diff")
        bad += header_problems(name, header)
        bad += citation_problems(name, message, files)
        bad += rewrap_problems(name, files, base)
        if kernel:
            bad += kernel_message_problems(text, name)
        base.record(files)
    return bad


def on_linux_host():
    return sys.platform.startswith("linux")


def check_kernel():
    patches = series(KERNEL)
    source = os.environ.get("AGENTRUN_KERNEL_SRC", "")
    bad = []
    if source and os.path.isdir(source):
        with Git(source) as kgit:
            if kgit.run("cat-file", "-e", f"{KERNEL_COMMIT}^{{commit}}", check=False).returncode != 0:
                return [f"AGENTRUN_KERNEL_SRC={source} does not hold the commit {KERNEL_COMMIT}"]
            base = SeriesLines(lambda path: lines_of(kgit.blob(f"{KERNEL_COMMIT}:{path}")))
            bad += patch_problems(KERNEL, patches, base, kernel=True)
            index = kgit.index()
            kgit("read-tree", f"{KERNEL_COMMIT}^{{tree}}", index=index)
            for patch in patches:
                result = kgit.run("apply", "--cached", "-p1", patch, index=index, check=False)
                if result.returncode != 0:
                    bad.append(
                        f"{rel(patch)} does not apply to {KERNEL_TAG} plus the patches before it: "
                        + result.stderr.decode(errors="replace").strip()
                    )
                    break
        applied = "applies to the clone in AGENTRUN_KERNEL_SRC"
    else:
        bad += patch_problems(KERNEL, patches, SeriesLines(lambda _path: None), kernel=True)
        applied = "not applied: AGENTRUN_KERNEL_SRC names no clone here"
        if source and os.environ.get("AGENTRUN_LINUX_SHELL") and not on_linux_host():
            if in_linux_shell(["check", KERNEL], {"AGENTRUN_KERNEL_SRC": source}) != 0:
                bad.append(f"the kernel series does not pass its check in {source} (through AGENTRUN_LINUX_SHELL)")
            applied = f"checked in {source} through AGENTRUN_LINUX_SHELL"
        elif source:
            bad.append(f"AGENTRUN_KERNEL_SRC={source} is not a directory")
    if not bad:
        say(f"ok   upstream/patches/{KERNEL}: {len(patches)} patches against {KERNEL_TAG} ({applied})")
    return bad


def lock_problems(tree):
    """A staged crate whose dependencies are not those of its entry in the tree's Cargo.lock: the
    tree's build takes the lock as it is and refuses such a crate."""
    with open(os.path.join(ROOT, "upstream", tree, "Cargo.lock"), "rb") as handle:
        entries = {entry["name"]: entry for entry in tomllib.load(handle)["package"]}
    packages = cargo_metadata()
    bad = []
    for name in closure(staged_roots(tree), packages):
        declared = [d for d in packages[name]["dependencies"] if d["kind"] != "dev"]
        needed = {d["name"] for d in declared if not d["optional"]}
        known = {d["name"] for d in declared}
        # An entry names a version after the name where the lock holds several.
        locked = {line.split()[0] for line in entries.get(name, {}).get("dependencies", [])}
        for what, names in (("lacks", needed - locked), ("still names", locked - known)):
            if names:
                bad.append(f"upstream/{tree}/Cargo.lock: the entry of {name} {what} {', '.join(sorted(names))}")
    return bad


def check(trees=None):
    """Every problem of the named trees (all of them by default), each printed as it is found."""
    trees = list(trees or (TREES + (KERNEL,)))
    bad = []
    with Git() as git:
        for tree in trees:
            try:
                found = check_kernel() if tree == KERNEL else check_tree(git, tree)
            except UpstreamError as error:
                found = [str(error)]
            for line in found:
                say(f"FAIL {line}")
            bad += found
    return bad


# ---------------------------------------------------------------- apply


def write_entry(path, mode, data):
    if os.path.lexists(path) and (os.path.isdir(path) and not os.path.islink(path)):
        shutil.rmtree(path)
    elif os.path.lexists(path):
        os.remove(path)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    if mode == "120000":
        os.symlink(data.decode(errors="surrogateescape"), path)
        return
    with open(path, "wb") as handle:
        handle.write(data)
    os.chmod(path, 0o755 if mode == "100755" else 0o644)


def prune_empty(directory, stop):
    while directory != stop and directory.startswith(stop) and os.path.isdir(directory) and not os.listdir(directory):
        os.rmdir(directory)
        directory = os.path.dirname(directory)


def apply(tree):
    if tree not in TREES:
        raise UpstreamError(f"apply takes a subtree ({', '.join(TREES)})")
    top = os.path.join(UPSTREAM, tree)
    with Git() as git:
        patches = series(tree)
        commit, _split = import_of(git, tree)
        expected = expected_tree(git, tree, commit, patches)
        actual = working_tree(git, tree, expected)
        out = git("diff-tree", "-r", "-z", "--no-renames", actual, expected)
        fields = [f for f in out.split("\0") if f]
        written = removed = 0
        for meta, path in zip(fields[::2], fields[1::2]):
            _src_mode, dst_mode, _src, dst, status = meta.lstrip(":").split(" ")
            full = os.path.join(top, path)
            if status.startswith("D"):
                if os.path.lexists(full):
                    os.remove(full)
                prune_empty(os.path.dirname(full), top)
                removed += 1
            else:
                write_entry(full, dst_mode, git.blob(dst))
                written += 1
    say(f"upstream/{tree}: import {commit[:12]} plus {len(patches)} patches: wrote {written}, removed {removed} paths")


# ---------------------------------------------------------------- stage


def cargo_metadata():
    for offline in (["--offline"], []):
        result = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"] + offline,
            cwd=ROOT,
            env=ENV,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        if result.returncode == 0:
            return {p["name"]: p for p in json.loads(result.stdout)["packages"]}
    raise UpstreamError("`cargo metadata` failed: " + result.stderr.strip())


def staged_roots(tree):
    path = os.path.join(patch_dir(tree), "staged")
    return [name for _, name in read_list(path)] if os.path.exists(path) else []


def closure(roots, packages):
    """The roots and their first-party normal and build dependencies, transitively."""
    seen, stack = set(), list(roots)
    for root in roots:
        if root not in packages:
            raise UpstreamError(f"{root} is not a package of the workspace")
    while stack:
        name = stack.pop()
        if name in seen:
            continue
        seen.add(name)
        for dep in packages[name]["dependencies"]:
            if dep["name"] in packages and dep.get("source") is None and dep.get("kind") in (None, "build"):
                stack.append(dep["name"])
    return sorted(seen)


PACKAGE_KEYS = ("name", "version", "edition", "rust-version", "license", "publish", "description", "links", "build")
DEPENDENCY_TABLES = ("dependencies", "build-dependencies")


def toml_key(key):
    if re.fullmatch(r"[A-Za-z0-9_-]+", key):
        return key
    if "'" not in key and "\n" not in key:
        return f"'{key}'"
    return json.dumps(key, ensure_ascii=False)


def toml_value(value):
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, str):
        return json.dumps(value, ensure_ascii=False)
    if isinstance(value, list):
        return "[" + ", ".join(toml_value(v) for v in value) + "]"
    if isinstance(value, dict):
        return "{ " + ", ".join(f"{toml_key(k)} = {toml_value(v)}" for k, v in value.items()) + " }"
    raise UpstreamError(f"cannot write {value!r} in a staged manifest")


def resolve_dependency(key, spec, workspace_deps, crate_dir, package_dirs):
    """A dependency spec with workspace inheritance resolved and first-party paths made staged."""
    spec = {"version": spec} if isinstance(spec, str) else dict(spec)
    if "default_features" in spec:
        spec["default-features"] = spec.pop("default_features")
    if spec.pop("workspace", False):
        base = workspace_deps.get(key)
        if base is None:
            raise UpstreamError(f"{key} is inherited from the workspace but not declared there")
        base = {"version": base} if isinstance(base, str) else dict(base)
        if "default_features" in base:
            base["default-features"] = base.pop("default_features")
        features = list(base.get("features", []))
        for feature in spec.pop("features", []):
            if feature not in features:
                features.append(feature)
        if features:
            base["features"] = features
        if spec.pop("optional", False):
            base["optional"] = True
        # A member may turn default features on, never off (Cargo's inheritance rule).
        if spec.pop("default-features", None) is True:
            base.pop("default-features", None)
        if spec:
            raise UpstreamError(f"{key}: cannot stage the inherited keys {sorted(spec)}")
        if "path" in base:
            base["path"] = os.path.join(ROOT, base["path"])
        spec = base
    elif "path" in spec:
        spec["path"] = os.path.join(crate_dir, spec["path"])
    if "path" in spec:
        target = package_dirs.get(os.path.realpath(spec["path"]))
        if target is None:
            raise UpstreamError(f"{key}: the path {spec['path']} is not a workspace package")
        spec["path"] = f"../{target}"
    if list(spec) == ["version"]:
        return spec["version"]
    return spec


def staged_manifest(package, packages, workspace):
    """The standalone manifest of a staged crate."""
    with open(package["manifest_path"], "rb") as handle:
        manifest = tomllib.load(handle)
    crate_dir = os.path.dirname(package["manifest_path"])
    package_dirs = {os.path.realpath(os.path.dirname(p["manifest_path"])): n for n, p in packages.items()}
    inherited = workspace.get("package", {})
    workspace_deps = workspace.get("dependencies", {})

    def dependencies(table):
        return {k: resolve_dependency(k, v, workspace_deps, crate_dir, package_dirs) for k, v in table.items()}

    source = manifest["package"]
    fields = {}
    for key in PACKAGE_KEYS:
        if key in source:
            value = source[key]
            if isinstance(value, dict) and value.get("workspace"):
                if key not in inherited:
                    raise UpstreamError(f"{package['name']}: {key} is inherited but the workspace has none")
                value = inherited[key]
            fields[key] = value
    for key in ("autobins", "autoexamples", "autotests", "autobenches"):
        fields[key] = False
    out = [
        f"{STAGE_MARK} from {rel(package['manifest_path'])}, for a build outside the workspace.",
        "# Do not edit: the next stage rewrites it.",
        "",
        "[package]",
    ]
    out += [f"{toml_key(k)} = {toml_value(v)}" for k, v in fields.items()]
    for table in ("lib", "features"):
        if manifest.get(table):
            out += ["", f"[{table}]"] + [f"{toml_key(k)} = {toml_value(v)}" for k, v in manifest[table].items()]
    for table in DEPENDENCY_TABLES:
        if manifest.get(table):
            out += ["", f"[{table}]"] + [f"{toml_key(k)} = {toml_value(v)}" for k, v in dependencies(manifest[table]).items()]
    for cfg, tables in manifest.get("target", {}).items():
        for table in DEPENDENCY_TABLES:
            if tables.get(table):
                out += ["", f"[target.{toml_key(cfg)}.{table}]"]
                out += [f"{toml_key(k)} = {toml_value(v)}" for k, v in dependencies(tables[table]).items()]
    return "\n".join(out) + "\n"


def crate_files(package):
    """(relative path, absolute path) of the files a staged crate needs: its sources, not its tests."""
    crate_dir = os.path.dirname(package["manifest_path"])
    out = {}
    for base, dirs, files in os.walk(os.path.join(crate_dir, "src")):
        dirs[:] = sorted(d for d in dirs if d not in ("target", "node_modules"))
        for name in files:
            if name.endswith(".test.rs"):
                continue
            full = os.path.join(base, name)
            out[os.path.relpath(full, crate_dir).replace(os.sep, "/")] = full
    for target in package["targets"]:
        if "custom-build" in target["kind"]:
            out[os.path.relpath(target["src_path"], crate_dir).replace(os.sep, "/")] = target["src_path"]
            build_dir = os.path.join(crate_dir, "build")
            for base, _dirs, files in os.walk(build_dir):
                for name in files:
                    full = os.path.join(base, name)
                    out[os.path.relpath(full, crate_dir).replace(os.sep, "/")] = full
    return out


def tree_files(tree, git):
    """(relative path, absolute path) of the working copy of upstream/<tree>, ignored files left out
    except those its import plus series has."""
    prefix = f"upstream/{tree}/"
    listed = git("ls-files", "-z", "-c", "-o", "--exclude-standard", "--", prefix, literal=True)
    paths = {p[len(prefix) :] for p in listed.split("\0") if p.startswith(prefix)}
    try:
        commit, _split = import_of(git, tree)
        expected = expected_tree(git, tree, commit, series(tree))
        paths |= {p for p in git("ls-tree", "-r", "-z", "--name-only", expected).split("\0") if p}
    except UpstreamError as error:
        say(f"note: staging the working copy as it is ({error})")
    out = {}
    for path in paths:
        full = os.path.join(ROOT, prefix, path)
        if os.path.lexists(full) and not os.path.isdir(full):
            out[path] = full
    return out


def file_mode(path):
    return 0o755 if os.stat(path).st_mode & 0o111 else 0o644


def sync_file(data_or_source, destination):
    """Write a staged file unless it already holds these bytes; True when it was written.

    `data_or_source` is bytes, or the path of a file (a symbolic link is staged as one).
    """
    if isinstance(data_or_source, str) and os.path.islink(data_or_source):
        link = os.readlink(data_or_source)
        if os.path.islink(destination) and os.readlink(destination) == link:
            return False
        if os.path.lexists(destination):
            shutil.rmtree(destination) if os.path.isdir(destination) and not os.path.islink(destination) else os.remove(destination)
        os.makedirs(os.path.dirname(destination), exist_ok=True)
        os.symlink(link, destination)
        return True
    if isinstance(data_or_source, str):
        with open(data_or_source, "rb") as handle:
            data = handle.read()
        mode = file_mode(data_or_source)
    else:
        data, mode = data_or_source, 0o644
    if os.path.isfile(destination) and not os.path.islink(destination):
        with open(destination, "rb") as handle:
            if handle.read() == data:
                if file_mode(destination) != mode:
                    os.chmod(destination, mode)
                return False
    if os.path.lexists(destination):
        shutil.rmtree(destination) if os.path.isdir(destination) and not os.path.islink(destination) else os.remove(destination)
    os.makedirs(os.path.dirname(destination), exist_ok=True)
    temporary = destination + ".staging"
    with open(temporary, "wb") as handle:
        handle.write(data)
    os.chmod(temporary, mode)
    os.replace(temporary, destination)
    return True


def remove_stale(directory, keep, state=None):
    """Remove the files under `directory` that are not kept: those listed in `state` (what an
    earlier stage wrote) when given, else every file but a `target` directory's."""
    if state is not None:
        candidates = state
    else:
        candidates = []
        for base, dirs, files in os.walk(directory):
            dirs[:] = [d for d in dirs if d != "target"]
            candidates += [os.path.relpath(os.path.join(base, f), directory).replace(os.sep, "/") for f in files]
    removed = 0
    for path in candidates:
        if path in keep:
            continue
        full = os.path.join(directory, path)
        if os.path.lexists(full) and not os.path.isdir(full):
            os.remove(full)
            prune_empty(os.path.dirname(full), directory)
            removed += 1
    return removed


def stage(tree, directory):
    """Stage upstream/<tree> and its closure under `directory`; returns the staged sources' digest."""
    if tree not in TREES:
        raise UpstreamError(f"stage takes a subtree ({', '.join(TREES)})")
    directory = os.path.abspath(directory)
    if directory == ROOT or directory.startswith(ROOT + os.sep):
        raise UpstreamError("stage outside the repository (its workspace would claim the staged crates)")
    packages = cargo_metadata()
    with open(os.path.join(ROOT, "Cargo.toml"), "rb") as handle:
        workspace = tomllib.load(handle)["workspace"]
    crates = closure(staged_roots(tree), packages)
    every_staged = set()
    for other in TREES:
        every_staged |= set(closure(staged_roots(other), packages))
    digest = hashlib.sha256()
    written = 0

    def account(label, data_or_source):
        digest.update(label.encode() + b"\0")
        if isinstance(data_or_source, str) and os.path.islink(data_or_source):
            digest.update(b"link\0" + os.readlink(data_or_source).encode(errors="surrogateescape"))
        elif isinstance(data_or_source, str):
            with open(data_or_source, "rb") as handle:
                digest.update(oct(file_mode(data_or_source)).encode() + b"\0" + handle.read())
        else:
            digest.update(b"0o644\0" + data_or_source)
        digest.update(b"\0")

    # The tree.
    with Git() as git:
        files = tree_files(tree, git)
    top = os.path.join(directory, tree)
    for path in sorted(files):
        account(f"{tree}/{path}", files[path])
        written += sync_file(files[path], os.path.join(top, path))
    state_path = os.path.join(directory, f".staged-{tree}")
    previous = []
    if os.path.exists(state_path):
        with open(state_path, encoding="utf-8", errors="surrogateescape") as handle:
            previous = [line for line in handle.read().split("\n") if line]
    removed = remove_stale(top, set(files), previous)
    with open(state_path, "w", encoding="utf-8", errors="surrogateescape") as handle:
        handle.write("".join(f"{p}\n" for p in sorted(files)))

    # The closure.
    staged = os.path.join(directory, "agentrun")
    for name in crates:
        package = packages[name]
        crate = os.path.join(staged, name)
        files = crate_files(package)
        manifest = staged_manifest(package, packages, workspace).encode()
        for path in sorted(files):
            account(f"agentrun/{name}/{path}", files[path])
            written += sync_file(files[path], os.path.join(crate, path))
        account(f"agentrun/{name}/Cargo.toml", manifest)
        written += sync_file(manifest, os.path.join(crate, "Cargo.toml"))
        removed += remove_stale(crate, set(files) | {"Cargo.toml"})
    if os.path.isdir(staged):
        for name in sorted(os.listdir(staged)):
            manifest_path = os.path.join(staged, name, "Cargo.toml")
            if name in every_staged or not os.path.isfile(manifest_path):
                continue
            with open(manifest_path, encoding="utf-8", errors="replace") as handle:
                if handle.read().startswith(STAGE_MARK):
                    shutil.rmtree(os.path.join(staged, name))
                    removed += 1
    say(
        f"staged upstream/{tree} and {len(crates)} crates ({', '.join(crates) or 'none'}) in {directory}: "
        f"{written} files written, {removed} removed; sources sha256 {digest.hexdigest()}"
    )
    return digest.hexdigest()


# ---------------------------------------------------------------- test


def in_linux_shell(args, env=None):
    """Run this script with `args` through AGENTRUN_LINUX_SHELL; returns its exit status."""
    prefix = shlex.split(os.environ["AGENTRUN_LINUX_SHELL"])
    assignments = " ".join(f"{k}={shlex.quote(v)}" for k, v in (env or {}).items())
    command = (
        f"cd {shlex.quote(ROOT)} && exec env -u AGENTRUN_LINUX_SHELL {assignments} "
        f"python3 scripts/upstream.py {' '.join(shlex.quote(a) for a in args)}"
    )
    say(f"  through AGENTRUN_LINUX_SHELL: {command}")
    return subprocess.run(prefix + ["bash", "-lc", command], env=ENV).returncode


def work_root():
    configured = os.environ.get("AGENTRUN_UPSTREAM_WORK")
    if configured:
        return os.path.abspath(configured)
    cache = os.environ.get("XDG_CACHE_HOME") or os.path.join(os.path.expanduser("~"), ".cache")
    return os.path.join(cache, "agentrun", "upstream")


PASSED = re.compile(r"^test result: (\w+)\. (\d+) passed; (\d+) failed", re.M)


def passed_count(output):
    """Tests run by a `cargo test` output, or None when a result is not `ok`."""
    total = 0
    for status, passed, failed in PASSED.findall(output):
        if status != "ok" or int(failed):
            return None
        total += int(passed)
    return total


def run_streaming(cmd, cwd, env):
    say("  $ " + " ".join(shlex.quote(c) for c in cmd))
    process = subprocess.Popen(cmd, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    lines = []
    for line in process.stdout:
        lines.append(line)
        sys.stdout.write(line)
        sys.stdout.flush()
    return process.wait(), "".join(lines)


NETNS_RUNNER = """#!/bin/bash
# Runs a test binary as root in a network namespace of its own, with loopback up and IPv6 off.
# sudo resets the environment, so the variables cargo sets for a test are passed on by name.
set -euo pipefail
if [ "${1:-}" = "--in-namespace" ]; then
    shift
    ip link set lo up
    for knob in all default lo; do
        if [ -e "/proc/sys/net/ipv6/conf/$knob/disable_ipv6" ]; then
            echo 1 > "/proc/sys/net/ipv6/conf/$knob/disable_ipv6"
        fi
    done
    exec "$@"
fi
if [ "$(id -u)" -eq 0 ]; then
    exec unshare --net -- "$0" --in-namespace "$@"
fi
keep=()
while IFS='=' read -r -d '' name value; do
    case "$name" in CARGO*|RUST*) keep+=("$name=$value") ;; esac
done < <(env -0)
exec sudo -n env "${keep[@]}" unshare --net -- "$0" --in-namespace "$@"
"""


def firecracker_runner(work):
    """The cargo runner that starts each test binary as root in a new network namespace."""
    for device in ("/dev/kvm", "/dev/net/tun"):
        if not os.path.exists(device):
            raise UpstreamError(f"Firecracker's tests need {device}, which this host lacks")
    for tool in ("bash", "unshare", "ip"):
        if not shutil.which(tool):
            raise UpstreamError(f"Firecracker's tests need {tool} (bash, util-linux, iproute2)")
    if os.geteuid() != 0 and subprocess.run(["sudo", "-n", "true"], env=ENV).returncode != 0:
        raise UpstreamError("Firecracker's tests run as root: run as root or allow `sudo -n`")
    runner = os.path.join(work, "netns-test-runner.sh")
    sync_file(NETNS_RUNNER.encode(), runner)
    os.chmod(runner, 0o755)
    return [runner]


def run_selections(tree, root, selections, cargo_args, test_args, env):
    bad = []
    total = 0
    for package, filter_, extra in selections:
        cmd = ["cargo", "test", "--locked", "--no-fail-fast", "-p", package] + cargo_args + extra
        cmd += ["--", filter_] + test_args
        status, output = run_streaming(cmd, root, env)
        label = f"{package} {filter_}" + (f" {' '.join(extra)}" if extra else "")
        found = outcome_problems(tree, label, status, output)
        if not found:
            count = passed_count(output)
            say(f"ok   upstream/{tree}: `{label}`: {count} tests passed")
            total += count
        bad += found
    return bad, total


def outcome_problems(tree, label, status, output):
    """A selection fails when cargo fails, a result is not ok, or it ran no test."""
    count = passed_count(output)
    if status != 0 or count is None:
        return [f"upstream/{tree}: `{label}` failed"]
    if count == 0:
        return [f"upstream/{tree}: `{label}` ran no test (a suite that runs no test fails)"]
    return []


def test(tree):
    if tree not in TREES:
        raise UpstreamError(f"test takes a subtree ({', '.join(TREES)})")
    patches = series(tree)
    selections = test_selections(tree)
    bad = selection_problems(tree, patches, selections)
    if bad:
        return bad
    if not selections:
        say(f"ok   upstream/{tree}: no carried patch and no listed test: nothing to run")
        return []
    if not (on_linux_host() and os.path.exists("/dev/kvm")):
        if os.environ.get("AGENTRUN_LINUX_SHELL"):
            if in_linux_shell(["test", tree]) != 0:
                return [f"upstream/{tree}: the tests failed on the host of AGENTRUN_LINUX_SHELL"]
            return []
        return [
            f"upstream/{tree}: its tests need a Linux host with /dev/kvm; set AGENTRUN_LINUX_SHELL to a "
            "command prefix that runs a command on one where this repository is at the same path "
            "(for example `limactl shell agentrun --`)"
        ]
    work = os.path.join(work_root(), tree)
    stage(tree, work)
    root = os.path.join(work, tree)
    env = dict(ENV, CARGO_TARGET_DIR=os.path.join(work, "target"), RUST_BACKTRACE="1", CARGO_TERM_COLOR="never")
    if tree == "firecracker":
        runner = firecracker_runner(work)
        env.update(RUST_TEST_THREADS="1", CARGO_PROFILE_CI_DEBUG="0")
        cargo_args = ["--profile", "ci", "--config", "target.'cfg(target_os = \"linux\")'.runner = " + json.dumps(runner)]
        bad, total = run_selections(tree, root, selections, cargo_args, ["--test-threads=1"], env)
    else:
        env.update(CARGO_PROFILE_DEV_DEBUG="0", CARGO_PROFILE_TEST_DEBUG="0")
        bad, total = run_selections(tree, root, selections, [], [], env)
    if not bad:
        say(f"ok   upstream/{tree}: {total} tests of {len(selections)} selections passed")
    return bad


# ---------------------------------------------------------------- entry


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("stage", help="stage a subtree and its first-party closure for a build")
    p.add_argument("tree", choices=TREES)
    p.add_argument("dir")
    p = sub.add_parser("check", help="each tree is its import plus its series; the patches keep the carry rules")
    p.add_argument("trees", nargs="*", choices=TREES + (KERNEL,))
    p = sub.add_parser("apply", help="rewrite a subtree as its import plus its series")
    p.add_argument("tree", choices=TREES)
    p = sub.add_parser("test", help="run the tests of a subtree's carried patches")
    p.add_argument("tree", choices=TREES)
    args = parser.parse_args(argv)
    try:
        if args.command == "stage":
            stage(args.tree, args.dir)
        elif args.command == "check":
            if check(args.trees):
                return 1
        elif args.command == "apply":
            apply(args.tree)
        elif args.command == "test":
            bad = test(args.tree)
            for line in bad:
                say(f"FAIL {line}")
            if bad:
                return 1
    except UpstreamError as error:
        say(f"FAIL {error}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
