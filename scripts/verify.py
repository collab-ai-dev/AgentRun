#!/usr/bin/env python3
"""The verification entry point: every gate of the repository, in order.

Usage:
    python3 scripts/verify.py [--skip NAME[,NAME...]] [--only NAME[,NAME...]] [--list]

A failed gate stops the run. A gate that cannot run in this environment fails the run, except the
skippable gates named with --skip (or AGENTRUN_VERIFY_SKIP); each skipped gate prints a SKIP line,
and the last line lists every gate that did not run, so a green run never hides one. A name that
is not a skippable gate is refused. A test suite that runs no test fails.

Each boundary check first proves itself on a planted violation before it reads the workspace.

Standard library only.
"""

import argparse
import importlib.util
import json
import os
import re
import resource
import subprocess
import sys
import tempfile
import tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SKIPPABLE = ("cargo-deny", "e2b-conformance", "doc-commands", "store-postgres")
ENV = dict(os.environ, LC_ALL="C")
# What the test programs may hold open, where the system lets them.
OPEN_FILES = 65536


class GateFailure(Exception):
    pass


def run(cmd, cwd=ROOT, capture=False, env=None, excerpt=lambda out: out[-8000:]):
    printable = " ".join(cmd)
    print(f"  $ {printable}", flush=True)
    result = subprocess.run(
        cmd,
        cwd=cwd,
        env=env or ENV,
        stdout=subprocess.PIPE if capture else None,
        stderr=subprocess.STDOUT if capture else None,
        text=True,
    )
    if result.returncode != 0:
        if capture and result.stdout:
            print(excerpt(result.stdout))
        raise GateFailure(f"`{printable}` exited {result.returncode}")
    return result.stdout if capture else ""


def have(tool):
    from shutil import which

    return which(tool) is not None


# ---------------------------------------------------------------- the workspace model


class Crate:
    def __init__(self, pkg, root):
        self.name = pkg["name"]
        self.manifest = pkg["manifest_path"]
        self.dir = os.path.dirname(self.manifest)
        self.rel = os.path.relpath(self.dir, root).replace(os.sep, "/")
        parts = self.rel.split("/")
        if parts[0] == "crates" and len(parts) == 3:
            self.domain, self.component = parts[1], parts[2]
        elif self.rel == "sdks/rust":
            self.domain, self.component = "sdk", "sdk"
        else:
            self.domain, self.component = "other", parts[-1]
        self.targets = pkg["targets"]
        self.deps = pkg["dependencies"]

    def is_binary(self):
        return any("bin" in t["kind"] for t in self.targets)

    def is_library(self):
        return any(k in ("lib", "proc-macro", "rlib") for t in self.targets for k in t["kind"])

    def first_party_edges(self, names, kinds=(None, "build", "dev")):
        return {d["name"] for d in self.deps if d["name"] in names and d.get("kind") in kinds}


_WORKSPACE = None


def workspace():
    global _WORKSPACE
    if _WORKSPACE is None:
        out = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"],
            cwd=ROOT,
            env=ENV,
            stdout=subprocess.PIPE,
            text=True,
            check=False,
        )
        if out.returncode != 0:
            out = subprocess.run(
                ["cargo", "metadata", "--format-version", "1", "--no-deps"],
                cwd=ROOT,
                env=ENV,
                stdout=subprocess.PIPE,
                text=True,
                check=True,
            )
        meta = json.loads(out.stdout)
        crates = [Crate(p, ROOT) for p in meta["packages"]]
        _WORKSPACE = {c.name: c for c in crates}
    return _WORKSPACE


def rust_files(directory, include_tests=True):
    for base, dirs, files in os.walk(directory):
        dirs[:] = [d for d in dirs if d not in ("target", "node_modules", ".git")]
        for f in files:
            if not f.endswith(".rs"):
                continue
            if not include_tests and f.endswith(".test.rs"):
                continue
            yield os.path.join(base, f)


def read(path):
    with open(path, encoding="utf-8", errors="replace") as handle:
        return handle.read()


def strip(name):
    return name[len("agentrun-"):] if name.startswith("agentrun-") else name


# ---------------------------------------------------------------- boundary rules over a graph


PROCESS = {"agentrun-node", "agentrun-remote", "agentrun-owner-ingress", "agentrun-egress"}
BACKENDS = {"agentrun-vmm-firecracker", "agentrun-vmm-cloud-hypervisor", "agentrun-vmm-simulated"}
COW_CLOSURE = {"agentrun-block-sys", "agentrun-error", "agentrun-error-macro"}
SENTRY_ALLOWED = {
    "agentrun-allocator",
    "agentrun-error",
    "agentrun-error-macro",
    "agentrun-metrics",
    "agentrun-metrics-macro",
}
KUBE = {"kube", "k8s-openapi", "kube-runtime", "kube-client"}
SQL_DRIVERS = {"rusqlite", "postgres", "tokio-postgres", "sqlx", "libsqlite3-sys"}
SQL_HOMES = {"agentrun-node-store", "agentrun-cp-store"}


def layer_violations(domains, edges):
    """domains: name -> domain; edges: name -> set of first-party names (all kinds)."""
    bad = []
    vmm_extra = {"agentrun-cow", "agentrun-chains", "agentrun-block-sys"}
    guest_extra = {"agentrun-sentry-control", "agentrun-sentry-memory"}
    for name, targets in edges.items():
        d = domains[name]
        for t in targets:
            td = domains.get(t)
            rule = None
            if d == "common" and td != "common":
                rule = 1
            elif d == "vmm" and not (td in ("common", "vmm") or t in vmm_extra):
                rule = 2
            elif name in PROCESS and (t in PROCESS or t in BACKENDS):
                rule = 4
            elif name in ("agentrun-remote", "agentrun-net", "agentrun-egress") and t in (
                "agentrun-node-store",
                "agentrun-node",
            ):
                rule = 6
            elif d == "control-plane" and td not in ("common", "control-plane"):
                rule = 8
            elif d == "data-plane" and not (td == "common" or td == "sdk"):
                rule = 8
            elif d == "guest" and not (td in ("common", "guest") or t in guest_extra):
                rule = 9
            elif d == "sdk" and td != "common":
                rule = 11
            elif td == "tools" and name != "agentrun-bench":
                rule = 11
            if rule is not None:
                bad.append(f"{name} -> {t} breaks layering rule {rule}")
    return bad


def closure(start, edges):
    seen, stack = set(), [start]
    while stack:
        for t in edges.get(stack.pop(), ()):
            if t not in seen:
                seen.add(t)
                stack.append(t)
    return seen


def closure_violations(domains, edges):
    bad = []
    if "agentrun-cow" in edges:
        extra = closure("agentrun-cow", edges) - COW_CLOSURE
        if extra:
            bad.append(f"the COW engine's closure grew: {sorted(extra)}")
    if "agentrun-node-channel" in edges:
        extra = {
            t
            for t in closure("agentrun-node-channel", edges)
            if domains.get(t) != "common" and t != "agentrun-vmm-ir"
        }
        if extra:
            bad.append(f"the node channel's closure grew: {sorted(extra)}")
    for name, d in domains.items():
        if d == "sentry":
            extra = {
                t for t in closure(name, edges) if domains.get(t) != "sentry" and t not in SENTRY_ALLOWED
            }
            if extra:
                bad.append(f"{name} reaches outside the sentry: {sorted(extra)}")
    return bad


def prove(check, planted, label):
    """A check proves itself: it must report the planted violation."""
    if not check(*planted):
        raise GateFailure(f"the {label} check did not catch its planted violation")


def graph():
    ws = workspace()
    names = set(ws)
    domains = {n: c.domain for n, c in ws.items()}
    edges = {n: c.first_party_edges(names) for n, c in ws.items()}
    return domains, edges


# ---------------------------------------------------------------- gates


def linked_modules(root):
    """Where `node_modules` under `root` is a link: `npm ci` empties what is behind it."""
    path = os.path.join(root, "node_modules")
    if not os.path.islink(path):
        return ""
    return (
        f"{path} is a symbolic link to {os.readlink(path)}: `npm ci` empties the directory behind "
        "it, which belongs to another checkout. Remove the link; the gate installs the packages here"
    )


def installed_modules(root):
    """Whether `node_modules` under `root` is what the lock file names. npm keeps a copy of the lock
    in it, which it writes once an install is whole."""

    def packages(*path):
        try:
            found = json.loads(read(os.path.join(root, *path))).get("packages", {})
        except (OSError, ValueError):
            return None
        return {name: package for name, package in found.items() if name}

    wanted = packages("package-lock.json")
    return wanted is not None and wanted == packages("node_modules", ".package-lock.json")


def gate_contracts():
    if not os.path.exists(os.path.join(ROOT, "package.json")):
        raise GateFailure("package.json is missing: the code generation toolchain is not set up")
    with tempfile.TemporaryDirectory() as tmp:
        os.symlink(os.path.join(tmp, "elsewhere"), os.path.join(tmp, "node_modules"))
        prove(linked_modules, (tmp,), "linked node_modules")
    with tempfile.TemporaryDirectory() as tmp:
        with open(os.path.join(tmp, "package-lock.json"), "w", encoding="utf-8") as lock:
            json.dump({"packages": {"": {}, "node_modules/a": {"version": "1.0.0"}}}, lock)
        prove(lambda root: not installed_modules(root), (tmp,), "missing node_modules")
    if refusal := linked_modules(ROOT):
        raise GateFailure(refusal)
    if not have("npm"):
        raise GateFailure("npm is not installed")
    # `npm ci` empties the directory first: one that is cut off, or that runs beside another gate,
    # leaves none.
    if not installed_modules(ROOT):
        run(["npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund"])
    scripts = json.loads(read(os.path.join(ROOT, "package.json"))).get("scripts", {})
    for script in ("check:codegen", "test:codegen", "check:spec-routes", "check:generated-typescript"):
        if script in scripts:
            run(["npm", "run", "--silent", script])
        elif script == "check:codegen":
            raise GateFailure("package.json has no check:codegen script")
    run(["cargo", "run", "--locked", "-q", "-p", "agentrun-codegen", "--", "vectors"])


def gate_format():
    run(["cargo", "fmt", "--all", "--check"])


def gate_crate_names():
    def names_bad(crates):
        bad = []
        for name, domain, component in crates:
            if domain == "sdk":
                want = "agentrun-sdk"
            elif domain == "vmm":
                want = f"agentrun-vmm-{component}"
            elif domain == "control-plane":
                want = f"agentrun-cp-{component}"
            elif domain == "data-plane":
                want = f"agentrun-dp-{component}"
            elif domain == "other":
                bad.append(f"{name} lives outside crates/<domain>/<component>")
                continue
            else:
                want = f"agentrun-{component}"
            if name != want:
                bad.append(f"{name} should be named {want}")
        return bad

    prove(names_bad, ([("agentrun-x", "vmm", "x")],), "crate names")
    bad = names_bad([(c.name, c.domain, c.component) for c in workspace().values()])
    if bad:
        raise GateFailure("; ".join(bad))


EXEMPT_ALLOCATOR = {"agentrun-codegen", "agentrun-linux-agent"}


def gate_dependency_policy():
    ws = workspace()
    domains, edges = graph()

    # Planted violations first.
    prove(lambda d, e: layer_violations(d, e), ({"a": "common", "b": "runtime"}, {"a": {"b"}, "b": set()}), "layer matrix")
    prove(
        lambda d, e: closure_violations(d, e),
        ({"agentrun-cow": "runtime", "agentrun-x": "common"}, {"agentrun-cow": {"agentrun-x"}, "agentrun-x": set()}),
        "closure",
    )

    bad = layer_violations(domains, edges) + closure_violations(domains, edges)

    # thiserror nowhere in first-party crates; Kubernetes only in the operator; SQL drivers only in
    # the two stores.
    for name, crate in ws.items():
        dep_names = {d["name"] for d in crate.deps}
        if "thiserror" in dep_names:
            bad.append(f"{name} depends on thiserror")
        if dep_names & KUBE and name != "agentrun-cp-operator":
            bad.append(f"{name} depends on a Kubernetes crate")
        if dep_names & SQL_DRIVERS and name not in SQL_HOMES:
            bad.append(f"{name} depends on a SQL driver")
        # One checksum function for the platform: the slower crate stays where both VMMs link it
        # and where the bench compares it.
        slow = any(d["name"] == "crc32c" and d.get("kind") is None for d in crate.deps)
        if slow and name not in ("agentrun-cow", "agentrun-bench"):
            bad.append(f"{name} computes CRC32C with the crc32c crate (use agentrun_artifact_format)")

    # The allocator: every binary but the exempt ones links it; no library does.
    for name, crate in ws.items():
        links = any(d["name"] == "agentrun-allocator" and d.get("kind") is None for d in crate.deps)
        if crate.is_binary() and name not in EXEMPT_ALLOCATOR:
            if not links:
                bad.append(f"binary {name} does not link agentrun-allocator")
            for target in crate.targets:
                if "bin" in target["kind"] and "agentrun_allocator" not in read(target["src_path"]):
                    bad.append(f"binary {target['name']} does not name agentrun_allocator in its entry file")
        elif links and not crate.is_binary():
            bad.append(f"library {name} links agentrun-allocator")
    if bad:
        raise GateFailure("; ".join(bad))


def dep_ident(key, spec):
    package = spec.get("package") if isinstance(spec, dict) else None
    return (package or key).replace("-", "_"), key


def unused_dependencies(crate_dir, manifest, sources):
    """sources: dict kind -> concatenated text ('prod', 'test', 'build')."""
    bad = []

    def sections(prefix):
        out = dict(manifest.get(prefix, {}))
        for tgt in manifest.get("target", {}).values():
            out.update(tgt.get(prefix, {}))
        return out

    for key, spec in sections("dependencies").items():
        ident, _ = dep_ident(key, spec)
        in_prod = re.search(rf"\b{ident}\b", sources["prod"])
        if not in_prod:
            if re.search(rf"\b{ident}\b", sources["test"]):
                bad.append(f"{crate_dir}: {key} is used only by tests: make it a dev-dependency")
            else:
                bad.append(f"{crate_dir}: {key} is declared but not named by production code")
    for key, spec in sections("build-dependencies").items():
        ident, _ = dep_ident(key, spec)
        if not re.search(rf"\b{ident}\b", sources["build"]):
            bad.append(f"{crate_dir}: build-dependency {key} is not named by the build script")
    for key, spec in sections("dev-dependencies").items():
        ident, _ = dep_ident(key, spec)
        if not re.search(rf"\b{ident}\b", sources["test"]):
            bad.append(f"{crate_dir}: dev-dependency {key} is not named by any test")
    return bad


def crate_sources(crate):
    prod, test, build = [], [], []
    for path in rust_files(crate.dir):
        rel = os.path.relpath(path, crate.dir).replace(os.sep, "/")
        text = read(path)
        if rel == "build.rs" or rel.startswith("build/"):
            build.append(text)
        elif rel.endswith(".test.rs") or rel.split("/")[0] in ("tests", "benches", "examples"):
            test.append(text)
        else:
            prod.append(text)
    return {"prod": "\n".join(prod), "test": "\n".join(test), "build": "\n".join(build)}


def gate_unused_dependencies():
    prove(
        unused_dependencies,
        ("planted", {"dependencies": {"serde": "1"}}, {"prod": "fn main() {}", "test": "", "build": ""}),
        "unused dependencies",
    )
    bad = []
    for crate in workspace().values():
        manifest = tomllib.loads(read(crate.manifest))
        bad += unused_dependencies(crate.rel, manifest, crate_sources(crate))
    if bad:
        raise GateFailure("; ".join(bad))


def anyhow_violations(files):
    return [p for p, text in files if re.search(r"\banyhow\b", text)]


def gate_anyhow_boundary():
    prove(anyhow_violations, ([("lib.rs", "use anyhow::Result;")],), "anyhow boundary")
    files = []
    for crate in workspace().values():
        if crate.name == "agentrun-cp-sim":
            continue
        for target in crate.targets:
            if any(k in ("lib", "proc-macro") for k in target["kind"]):
                src_dir = os.path.dirname(target["src_path"])
                files += [(p, read(p)) for p in rust_files(src_dir, include_tests=False)]
    bad = anyhow_violations(files)
    if bad:
        raise GateFailure("a library names anyhow: " + ", ".join(bad))


SNAFU_DERIVE = re.compile(r"#\[derive\(([^)]*)\)\]")


def code_rule_violations(roots, files):
    """roots: list of (path, text) crate roots; files: list of (path, text) sources."""
    bad = []
    for path, text in roots:
        if not re.search(r"#!\[(?:forbid|deny)\([^)]*\bunsafe_code\b", text):
            bad.append(f"{path}: the crate root declares neither deny(unsafe_code) nor forbid(unsafe_code)")
    for path, text in files:
        if re.search(r"^\s*mod\s+tests\s*\{", text, re.M):
            bad.append(f"{path}: inline test module (use a sibling .test.rs file)")
        lines = text.split("\n")
        for i, line in enumerate(lines):
            m = SNAFU_DERIVE.search(line)
            if not m or "Snafu" not in m.group(1):
                continue
            derives = [d.strip() for d in m.group(1).split(",")]
            if "Debug" in derives:
                bad.append(f"{path}:{i + 1}: a snafu error derives Debug")
            # The attribute block around the derive must carry stack_trace_debug.
            j = i
            while j > 0 and (lines[j - 1].strip().startswith("#[") or lines[j - 1].strip().startswith("///")):
                j -= 1
            k = i
            while k + 1 < len(lines) and lines[k + 1].strip().startswith("#["):
                k += 1
            block = "\n".join(lines[j : k + 1])
            if "stack_trace_debug" not in block:
                bad.append(f"{path}:{i + 1}: a snafu error lacks #[stack_trace_debug]")
    return bad


def gate_code_rules():
    prove(
        code_rule_violations,
        ([("lib.rs", "//! x\n")], [("x.rs", "#[derive(Debug, Snafu)]\nenum E {}\nmod tests {\n}\n")]),
        "code rules",
    )
    roots, files = [], []
    for crate in workspace().values():
        for target in crate.targets:
            kinds = target["kind"]
            if any(k in ("lib", "proc-macro", "bin") for k in kinds):
                roots.append((target["src_path"], read(target["src_path"])))
        files += [(p, read(p)) for p in rust_files(crate.dir)]
    bad = code_rule_violations(roots, files)
    if bad:
        raise GateFailure("; ".join(bad))


def metrics_text_violations(files):
    return [p for p, text in files if re.search(r"#\s(?:HELP|TYPE)\s", text)]


def gate_metrics_text():
    prove(metrics_text_violations, ([("x.rs", 'w.write_str("# HELP x y");')],), "metrics text")
    files = []
    for crate in workspace().values():
        if crate.name in ("agentrun-metrics", "agentrun-metrics-macro"):
            continue
        files += [(p, read(p)) for p in rust_files(crate.dir, include_tests=False)]
    bad = metrics_text_violations(files)
    if bad:
        raise GateFailure("a crate other than agentrun-metrics writes Prometheus HELP/TYPE lines: " + ", ".join(bad))


METRIC_NAME = re.compile(r"\bagentrun_[a-z0-9_]+")


def collection_names(text):
    """The families of the collections that `text` declares: each field under the collection's
    prefix, or under the whole name that its attribute gives."""
    names = set()
    for m in re.finditer(r'#\[metrics\(prefix\s*=\s*"([^"]+)"\)\]', text):
        struct = re.compile(r"\bstruct\s+\w+[^{;]*\{(.*?)^\s*\}", re.S | re.M).search(text, m.end())
        if not struct:
            continue
        body = re.sub(r"//[^\n]*", "", struct.group(1))
        field = r"((?:#\[(?:[^\[\]]|\[[^\]]*\])*\]\s*)*)(?:pub(?:\([^)]*\))?\s+)?([a-z_][a-z0-9_]*)\s*:(?!:)"
        for attrs, name in re.findall(field, body):
            given = re.search(r'\bname\s*=\s*"([^"]+)"', attrs)
            names.add(given.group(1) if given else m.group(1) + name)
    return names


def served_metric_names(files):
    """The families that the code declares: those of its collections, and a name that production
    code writes out."""
    served = set()
    for text in files:
        served |= collection_names(text)
        served.update(re.findall(r'"(agentrun_[a-z0-9_]*[a-z0-9])"', text))
    return served


def drill_metric_violations(scripts, served, crates):
    """A drill that reads a metric nobody serves reads nothing, and either never passes or never fails."""
    bad = []
    for path, text in scripts:
        for i, line in enumerate(text.split("\n")):
            for name in METRIC_NAME.findall(line):
                family = re.sub(r"_(?:bucket|sum|count)$", "", name)
                if name in served or family in served or name in crates:
                    continue
                if name.endswith("_") and any(s.startswith(name) for s in served):
                    continue
                bad.append(f"{path}:{i + 1}: {name}")
    return bad


def gate_drill_metrics():
    code = '#[metrics(prefix = "agentrun_x_")]\npub struct M {\n    /// Doc: text.\n    #[metric(name = "agentrun_b_total")]\n    pub c: Counter,\n    pub d: Gauge<(), 1>,\n}\n'
    served = served_metric_names([code])
    if served != {"agentrun_b_total", "agentrun_x_d"}:
        raise GateFailure(f"the drill metrics check reads the planted collection as {sorted(served)}")
    prove(drill_metric_violations, ([("x.sh", "grep agentrun_x_c x.prom")], served, set()), "drill metrics")
    files = []
    for crate in workspace().values():
        files += [read(p) for p in rust_files(crate.dir, include_tests=False)]
    crates = {name.replace("-", "_") for name in workspace()}
    scripts = [
        (os.path.join("scripts", name), read(os.path.join(ROOT, "scripts", name)))
        for name in sorted(os.listdir(os.path.join(ROOT, "scripts")))
        if name.endswith((".sh", ".py")) and name != "verify.py"
    ]
    bad = drill_metric_violations(scripts, served_metric_names(files), crates)
    if bad:
        raise GateFailure("a script reads a metric that no code declares: " + ", ".join(bad))


METRICS_PAGE = "docs/operations/metrics.md"
# The library's own examples and a benchmark's stand-ins: no process serves them.
METRICS_UNSERVED_CRATES = ("agentrun-metrics", "agentrun-metrics-macro", "agentrun-bench")


def declared_metric_names(files):
    """The families that a process serves for certain: those of its collections, and a name that a
    descriptor or a family's constructor takes. A quoted name alone may be a boot argument."""
    declared = set()
    for text in files:
        declared |= collection_names(text)
        declared.update(re.findall(r'\b(?:Descriptor::new|counter|gauge|histogram)\(\s*"(agentrun_[a-z0-9_]+)"', text))
    return declared


def documented_metric_violations(page, served, declared):
    """The metrics page names every family a process serves, in full, and none that no code has: an
    alert on such a one stays silent for good. `agentrun_x_*` stands for a whole group in prose; it
    documents none of them."""
    bad = []
    named = set()
    for i, line in enumerate(page.split("\n")):
        for token in re.findall(r"`([a-z][a-z0-9_]*\*?)(?:\{[^`]*\})?`", line):
            if token.endswith("*"):
                if token.startswith("agentrun_") and not any(s.startswith(token[:-1]) for s in served):
                    bad.append(f"line {i + 1} names the group {token}, of which no code has a family")
            elif token.startswith("agentrun_"):
                named.add(token)
                if token not in served:
                    bad.append(f"line {i + 1} names {token}, which no code has")
            elif "agentrun_" + token in declared:
                bad.append(f"line {i + 1} names {token} without its prefix")
    bad += [f"{name} is served and not named" for name in sorted(declared - named)]
    return bad


def gate_documented_metrics():
    known = {"agentrun_x_a", "agentrun_x_b"}
    prove(documented_metric_violations, ("`agentrun_x_a`, `agentrun_x_b`, `agentrun_x_c`", known, known), "a family of the page")
    prove(documented_metric_violations, ("`agentrun_x_a`", known, known), "a served family")
    prove(documented_metric_violations, ("`agentrun_x_a`, `agentrun_x_b`, `x_b`", known, known), "a shortened family")
    files = []
    for name, crate in workspace().items():
        if name not in METRICS_UNSERVED_CRATES:
            files += [read(p) for p in rust_files(crate.dir, include_tests=False)]
    bad = documented_metric_violations(
        read(os.path.join(ROOT, METRICS_PAGE)), served_metric_names(files), declared_metric_names(files)
    )
    if bad:
        raise GateFailure(f"{METRICS_PAGE}: " + "; ".join(bad))


# What reads a process's log in a drill: a helper that takes the text after the log it reads, or a
# grep on a line that names such a log.
LOG_HELPERS = r"\b(?:node_lines|mc_log_has|mc_logs_have|api_log_count|api_log_names|log_count|stops_of)\b"
LOG_ARGUMENT = r"""(?:\s+(?:"\$\([^()]*(?:\([^()]*\))?[^()]*\)"|"\$[^"]*"|\$\{?\w+\}?|\d+|-\S+))*\s+(?:"([^"$]*)"|'([^']*)')"""
LOG_READ = re.compile(LOG_HELPERS + LOG_ARGUMENT)
LOG_GREP = re.compile(r"\bgrep\b" + LOG_ARGUMENT)
LOG_NAMED = re.compile(r"\bacc_log_plain\b|\b(?:node|remote|net|api)_log\b")


def drill_log_violations(scripts, written):
    """A drill that looks for a line which no process writes waits for nothing, and fails or, where
    it wants the line absent, always passes. Judged are texts of two words and more; a pattern, and
    a text with numbers in it, is judged piece by piece."""
    bad = []
    for path, text in scripts:
        for i, line in enumerate(text.split("\n")):
            if line.lstrip().startswith("#"):
                continue
            read_for = LOG_READ.findall(line)
            if LOG_NAMED.search(line):
                read_for += LOG_GREP.findall(line)
            for double, single in read_for:
                for piece in re.split(r"[\\^$.*+?|()\[\]{}\d]+", double or single):
                    piece = piece.strip(" :")
                    if len(re.findall(r"[A-Za-z]{2,}", piece)) >= 2 and "=" not in piece and piece not in written:
                        bad.append(f"{path}:{i + 1}: {piece}")
    return bad


def gate_drill_logs():
    planted = [("x.sh", 'mc_log_has "$(node_log 0)" "a line nobody writes" || x\n')]
    prove(drill_log_violations, (planted, 'info!("a line somebody writes")'), "drill logs")
    grepped = [("x.sh", "n=\"$(acc_log_plain \"$(api_log)\" | grep -cF 'a line nobody writes')\"\n")]
    prove(drill_log_violations, (grepped, ""), "drill logs")
    if drill_log_violations(planted + grepped, 'info!("a line nobody writes")'):
        raise GateFailure("the drill logs check refuses a line that the code writes")
    written = []
    for crate in workspace().values():
        written += [read(p) for p in rust_files(crate.dir, include_tests=False)]
    # A text that goes on in the next line of its source is one text.
    written = re.sub(r"\\\n\s*", "", "\n".join(written))
    scripts = [
        (os.path.join("scripts", name), read(os.path.join(ROOT, "scripts", name)))
        for name in sorted(os.listdir(os.path.join(ROOT, "scripts")))
        if name.endswith(".sh")
    ]
    bad = drill_log_violations(scripts, written)
    if bad:
        raise GateFailure("a drill looks in a log for a text that no code writes: " + "; ".join(bad))


# A backticked name in a page is read as a setting when it stands under a section of a configuration
# file, or ends in a unit.
SETTING_SECTIONS = (
    "node|api|tls|auth|machine|diagnostics|capacity|lifecycle|classes|warm|hydration|publication|snapshot|vmm|cpu|remote"
    "|remote_block|remote_memory|remote_read|pool|network|mounts|artifact_storage|template|migration|replica|reclaim|store"
    "|redis|placement|rate_limits|restore|metrics|admin|collector|e2b|tenant|local_cow"
)
SETTING_UNITS = "secs|seconds|second|ms|us|ns|minutes|hours|days|bytes|kib|mib|gib|percent|permille|ratio|fraction"
SETTING_PAGES = ("artifacts", "control-plane", "guest", "inventories/settings.md", "lifecycle", "node", "operations", "security", "vmm")


def setting_violations(pages, known):
    """A setting on a page that no code reads: a file that sets it does not start, and an operator
    believes in a bound that nothing keeps."""
    name = re.compile(r"((?:[a-z][a-z0-9_]*\.)*)([a-z][a-z0-9_]*)(?:\s*=.*)?")
    bad = []
    for path, text in pages:
        for i, line in enumerate(text.split("\n")):
            for token in re.findall(r"`([^`]+)`", line):
                m = name.fullmatch(token)
                if not m or m.group(2) in known or m.group(2).startswith("agentrun_"):
                    continue
                prefix, last = m.groups()
                setting = re.match(rf"(?:{SETTING_SECTIONS})\.", prefix) or re.search(rf"_(?:{SETTING_UNITS})$", last)
                # A file's name has a dot too; the text says of a refused key that it is.
                if not setting or os.path.splitext(token)[1] in SETTING_FILE_TYPES or "refused" in line:
                    continue
                bad.append(f"{path}:{i + 1}: {token}")
    return bad


FLAG = re.compile(
    r"#\[arg\(((?:[^()]|\((?:[^()]|\([^()]*\))*\))*)\)\]\s*(?:(?:///[^\n]*|#\[[^\n]*\])\s*)*(?:pub(?:\([a-z]+\))?\s+)?([a-z_0-9]+)\s*:",
    re.S,
)
# A page that lists every flag of a program in tables, and the crate of that program.
FLAG_PAGES = {"docs/control-plane/workers.md": "agentrun-cp-admin"}
# The programs that an operator starts: each flag of theirs is on some page.
FLAG_CRATES = ("crates/control-plane/", "crates/data-plane/", "crates/runtime/")
# Programs for those who work on this repository.
FLAG_CRATES_LEFT_OUT = ("agentrun-cp-sim",)


def flags_of(text):
    """The options that a program declares, each with its default where the source gives a plain one."""
    flags = {}
    for options, field in FLAG.findall(text):
        long = re.search(r'\blong\b(?:\s*=\s*"([^"]+)")?', options)
        if not long:
            continue
        default = re.search(r'\bdefault_value(?:_t)?\s*=\s*("[^"]*"|[0-9][0-9_.]*)(?=\s*(?:,|$))', options)
        flags[(long.group(1) or field).replace("-", "_")] = default and default.group(1).replace("_", "").strip('"')
    return flags


def flag_table(text):
    """The flags in the first column of a page's tables headed `Flag`, each with the default beside it."""
    listed, columns = {}, None
    for line in text.split("\n"):
        cells = [c.strip() for c in line.strip().strip("|").split("|")] if line.startswith("|") else None
        if cells is None:
            columns = None
        elif columns is None:
            columns = cells
        elif columns[0] == "Flag" and not set(line) <= set("|-: "):
            names = [n.lstrip("-").replace("-", "_") for n in re.findall(r"`([^`]+)`", cells[0])]
            defaults = re.sub(r"\([^)]*\)|`", "", cells[1]) if columns[1] == "Default" else ""
            defaults = [d.strip() for d in re.sub(r"(?<=\d),(?=\d{3}\b)", "", defaults).split(",")]
            for i, name in enumerate(names):
                listed[name] = defaults[i] if len(defaults) == len(names) else None
    return listed


def flag_page_violations(page, flags):
    """Where a page that lists a program's flags and the program differ, in either direction."""
    listed = flag_table(page)
    bad = [f"it lists `{name}`, which the program does not take" for name in sorted(set(listed) - set(flags))]
    for name, default in sorted(flags.items()):
        if name not in listed:
            # One that is named beside the table with its own spelling is on the page too.
            if not re.search(rf"(?<![\w-])--{name.replace('_', '-')}(?![\w-])", page):
                bad.append(f"it does not name --{name.replace('_', '-')}")
        elif default is not None and listed[name] is not None and not same_default(listed[name], default):
            bad.append(f"it says {listed[name]} for `{name}`, and the default is {default}")
    return bad


def same_default(said, default):
    try:
        return float(said) == float(default)
    except ValueError:
        return said == default


def undocumented_flags(flags, pages):
    """The flags that no page names, neither as an option nor as a setting."""
    text = "\n".join(pages)
    named = set(re.findall(r"(?<![\w-])--([a-z][a-z0-9-]*[a-z0-9])", text))
    named = {n.replace("-", "_") for n in named} | set(re.findall(r"`(?:[a-z0-9_]+\.)*([a-z][a-z0-9_]*)`", text))
    return sorted(set(flags) - named)


def check_flag_pages(crates):
    code = (
        '#[arg(long, default_value_t = 1_000)]\n/// Doc.\npub first_ms: u64,\n'
        '#[arg(long = "second", conflicts_with_all = ["a", "b"])]\npub other: bool,\n#[arg(short)]\nx: bool,\n'
    )
    flags = flags_of(code)
    page = "| Flag | Default | Meaning |\n|---|---|---|\n| `first_ms`, `second` | {} | x |\n"
    if flags != {"first_ms": "1000", "second": None} or flag_page_violations(page.format("1,000, none"), flags):
        raise GateFailure(f"the check of flags reads the planted program as {flags}")
    prove(flag_page_violations, (page.format("2,000, none"), flags), "changed default")
    renamed = flag_page_violations(page.replace("second", "third").format("1,000, none"), flags)
    if len(renamed) != 2:
        raise GateFailure(f"the check of flags reads a planted page that names another flag as {renamed}")
    prove(undocumented_flags, (flags, ["`--first-ms` and seconds"]), "undocumented flag")
    pages = [read(os.path.join(b, f)) for b, _, fs in os.walk(os.path.join(ROOT, "docs")) for f in fs if f.endswith(".md")]
    bad = []
    for name, crate in sorted(crates.items()):
        where = os.path.relpath(crate.dir, ROOT) + "/"
        if not where.startswith(FLAG_CRATES) or name in FLAG_CRATES_LEFT_OUT:
            continue
        flags = {}
        for path in rust_files(crate.dir, include_tests=False):
            flags.update(flags_of(read(path)))
        bad += [f"no page names --{flag.replace('_', '-')} of {name}" for flag in undocumented_flags(flags, pages)]
        for page in (page for page, of in FLAG_PAGES.items() if of == name):
            bad += [f"{page}: {text}" for text in flag_page_violations(read(os.path.join(ROOT, page)), flags)]
    if bad:
        raise GateFailure("the pages and the flags of a program differ: " + "; ".join(bad))


SETTING_FILE_TYPES = {f".{t}" for t in "rs toml json md sh py sock service socket yaml yml slice scope target sqlite log key crt pem".split()}


def gate_documented_settings():
    planted = [("x.md", "`made_up_secs` (5), `node.made_up` and `node.real_ms`; `node.toml`, `other.made_up`\n")]
    found = setting_violations(planted, {"real_ms"})
    if len(found) != 2:
        raise GateFailure(f"the documented settings check reads the planted page as {found}")
    known = set()
    listed = subprocess.run(
        ["git", "ls-files", "crates", "deploy", "specs", "sdk"], cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True
    ).stdout.splitlines()
    for path in listed:
        if path.endswith((".rs", ".toml", ".yaml", ".yml", ".json", ".proto", ".env")) and not (
            path.endswith(".test.rs") or "/tests/" in path or "/benches/" in path
        ):
            full = os.path.join(ROOT, path)
            if os.path.isfile(full):
                known.update(re.findall(r"[a-z][a-z0-9_]*", read(full)))
    pages = []
    for place in SETTING_PAGES:
        full = os.path.join(ROOT, "docs", place)
        files = [full] if os.path.isfile(full) else [os.path.join(b, f) for b, _, fs in os.walk(full) for f in sorted(fs)]
        # The page of the metrics leaves their common prefix out; the gate of the drills knows them.
        pages += [(os.path.relpath(f, ROOT), read(f)) for f in files if f.endswith(".md") and not f.endswith("operations/metrics.md")]
    check_flag_pages(workspace())
    bad = setting_violations(pages, known)
    if bad:
        raise GateFailure(
            "a page names a setting that no code reads (name the constant, or say that it is not built): " + ", ".join(bad)
        )


# A node file's settings that no program reads for what they say, and why each may stay. One that
# is read after all, or that is gone, leaves this list.
SETTINGS_NOT_READ = {
    "started_high_watermark": "no disk device is kept after its last guest yet",
    "started_idle_secs": "no disk device is kept after its last guest yet",
    "build_fill_stall_secs": "no startup build waits for a fill yet",
    "playback_install": "no node starts a pager yet",
    "prefetch_pages": "no node starts a pager yet",
    "pager_recovery": "no node starts a pager yet",
    "serve_held_images": "the check of the file refuses true",
    "serve_overlay_startup_builds": "the check of the file refuses true",
    "trusted_direct": "the check of the file refuses any",
    "firmware_state": "the check of the file takes one value",
    "allow_shared_mount_server": "the check of the file is what asks for it",
}
NODE_CONFIG = "crates/runtime/node-config/src/"


def without_checks(text):
    """`text` without its comments and the bodies of the functions that only check a setting."""
    text = re.sub(r"//[^\n]*", "", text)
    kept, at = [], 0
    for m in re.finditer(r"fn \w*check\w*\s*(?:<[^>]*>)?\(", text):
        start = text.find("{", m.end())
        if m.start() < at or start < 0:
            continue
        depth, end = 0, start
        while end < len(text):
            depth += (text[end] == "{") - (text[end] == "}")
            end += 1
            if depth == 0:
                break
        kept.append(text[at:start])
        at = end
    return "".join(kept) + text[at:]


def unread_settings(config, code):
    """The fields of the settings' structs in `config` that nothing in `code` or `config` reads."""
    fields = set()
    for text in config:
        plain = re.sub(r"//[^\n]*", "", text)
        for m in re.finditer(r"deny_unknown_fields[^\]]*\)\]\s*(?:#\[[^\]]*\]\s*)*pub struct \w+ \{(.*?)\n\}", plain, re.S):
            fields.update(re.findall(r"^\s*pub (\w+):", m.group(1), re.M))
    read_names = set()
    for text in [*config, *code]:
        read_names.update(re.findall(r"\.\s*([a-z_][a-z0-9_]*)\b(?!\s*\()", without_checks(text)))
    return fields - read_names, fields


def gate_settings_read():
    planted = (
        "#[serde(default, deny_unknown_fields)]\npub struct A {\n    pub used: u32,\n    pub idle: u32,\n}\n"
        "impl A {\n    fn check(&self, c: &mut Check) {\n        c.at_least(self.idle, 1);\n    }\n}\n"
    )
    if unread_settings([planted], ["fn go(a: &A) { run(a.used) } // a.idle"])[0] != {"idle"}:
        raise GateFailure("the check of read settings does not find the planted one")
    listed = subprocess.run(
        ["git", "ls-files", "crates"], cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True
    ).stdout.splitlines()
    config, code = [], []
    for path in listed:
        aside = path.endswith(".test.rs") or "/tests/" in path or "/benches/" in path or "/examples/" in path
        if not path.endswith(".rs") or aside or not os.path.isfile(os.path.join(ROOT, path)):
            continue
        if path.startswith(NODE_CONFIG):
            config.append(read(os.path.join(ROOT, path)))
        elif not path.startswith(("crates/control-plane/", "crates/tools/")):
            code.append(read(os.path.join(ROOT, path)))
    unread, fields = unread_settings(config, code)
    bad = [f"nothing reads {name}" for name in sorted(unread - set(SETTINGS_NOT_READ))]
    bad += [f"{name} is read, or gone: take it off the list" for name in sorted(set(SETTINGS_NOT_READ) - unread)]
    if bad:
        raise GateFailure(f"of the node file's {len(fields)} settings: " + "; ".join(bad))


# The programs whose files the judge reads, and the sections a page may name a setting under.
DEFAULT_PROGRAMS = ("node", "api-server", "collector", "admin-worker")
SETTING_ALIASES = {"api": ("api_server", "placement")}
SIZES = {"KiB": 1 << 10, "MiB": 1 << 20, "GiB": 1 << 30, "TiB": 1 << 40}
TIMES = {"ms": 1, "s": 1_000, "min": 60_000, "h": 3_600_000}


def cell_parts(cell):
    """A cell's parts between commas, but for the commas of a number, of a list and of code."""
    parts, depth, code, part = [], 0, False, ""
    for i, c in enumerate(cell):
        code ^= c == "`"
        depth += (c in "[({") - (c in "])}") if not code else 0
        if c in ",;" and depth == 0 and not code and not re.match(r"\d{3}(?!\d)", cell[i + 1 :]):
            parts.append(part.strip())
            part = ""
        else:
            part += c
    return parts + [part.strip()]


def cell_settings(cell):
    """The settings a cell names in full: one without a dot lies beside the one before it."""
    names, section = [], ""
    for code in re.findall(r"`([^`]+)`", re.sub(r"\([^)]*\)", "", cell)):
        some = re.fullmatch(r"(.*)\{([^}]*)\}", code)
        for name in [some.group(1) + n.strip() for n in some.group(2).split(",")] if some else [code]:
            name = name.lstrip(".")
            if "." in name:
                section = name.rsplit(".", 1)[0] + "."
            names.append(name if "." in name else section + name)
    return names


def toml_default(setting, text):
    """The default a page states, as the file spells it; None for one that is a sentence."""
    text = text.strip()
    code = re.fullmatch(r"`([^`]*)`", text)
    if code:
        value = code.group(1)
        if "<" in value or not value:
            return None
        literal = re.fullmatch(r'true|false|\[[\["\d].*\]|\[\]|".*"|-?\d+(?:\.\d+)?', value)
        return value if literal else json.dumps(value)
    # `0 = built-in`: what the file holds, and what it stands for.
    text = re.sub(r"^(\d+) = .*", r"\1", text)
    if text in ("true", "false"):
        return text
    if text in ("on", "off"):
        return json.dumps(text)
    number = re.fullmatch(r"(\d[\d,]*(?:\.\d+)?)(?: (KiB|MiB|GiB|TiB|ms|s|min|h))?", text)
    if not number:
        return None
    value, unit = number.group(1).replace(",", ""), number.group(2)
    if unit is None:
        return value
    if unit in SIZES:
        per = next((SIZES[k] for k in SIZES if setting.endswith(f"_{k.lower()}")), 1)
        exact = float(value) * SIZES[unit] / per
    else:
        ends = {"_ms": 1, "_secs": 1_000, "_hours": 3_600_000}
        per = next((ends[k] for k in ends if setting.endswith(k)), None)
        if per is None:
            return None
        exact = float(value) * TIMES[unit] / per
    return str(int(exact)) if exact == int(exact) else str(exact)


def stated_defaults(pages):
    """Every setting that a table of a page states a default for: (where, setting, TOML value)."""
    stated = []
    for path, text in pages:
        columns = None
        for number, line in enumerate(text.split("\n"), 1):
            if not line.startswith("|"):
                columns = None
                continue
            cells = [c.strip() for c in line.strip().strip("|").split("|")]
            if columns is None:
                columns = cells
                continue
            if columns[0] not in ("Key", "Setting", "Flag") or "Default" not in columns or set(line) <= set("|-: "):
                continue
            # The admin worker is the program that takes its settings as flags.
            names = [f"admin.{n}" if columns[0] == "Flag" else n for n in cell_settings(cells[0])]
            if "(start value" in cells[columns.index("Default")]:
                continue  # Where a team starts: the program has none.
            # What follows a colon, or stands in brackets, says more of the default.
            said = re.sub(r"\s*\([^()]*(?:\([^()]*\)[^()]*)*\)", "", cells[columns.index("Default")])
            said = cell_parts(said.split(": ")[0])
            if len(said) != len(names):
                continue
            for name, one in zip(names, said):
                value = toml_default(name, one)
                if value is not None and re.fullmatch(r"[a-z0-9_]+(?:\.[a-z0-9_]+)+", name):
                    stated.append((f"{path}:{number}", name, value))
    return stated


def spellings(setting):
    """How a program's file may name a setting of a page, which may put the program before it."""
    section, rest = setting.split(".", 1)
    names = [setting] + ([rest] if "." in rest else [])
    return names + [f"{other}.{rest}" for other in SETTING_ALIASES.get(section, ())]


def default_violations(stated, judge):
    """The settings that a program takes and that no program has the stated default of, and those that
    the operator's pages state and no program takes: a file that sets one does not start."""
    asked = [(program, name, value) for _, setting, value in stated for name in spellings(setting) for program in DEFAULT_PROGRAMS]
    answers = dict(zip(asked, judge([f"{program}\t{name} = {value}" for program, name, value in asked])))
    bad, held = [], 0
    for where, setting, value in stated:
        said = {answers[(program, name, value)].split(" ")[0] for name in spellings(setting) for program in DEFAULT_PROGRAMS}
        held += "default" in said
        if "default" not in said and "other" in said:
            bad.append(f"{where} says {value} for `{setting}`")
        elif where.startswith("docs/operations/") and said == {"unknown"}:
            bad.append(f"{where} names `{setting}`, which no program's file takes")
    return bad, held


def gate_documented_defaults():
    def judge(lines):
        command = ["cargo", "run", "--locked", "--quiet", "-p", "agentrun-bench", "--example", "documented-defaults"]
        done = subprocess.run(command, cwd=ROOT, input="".join(f"{x}\n" for x in lines), stdout=subprocess.PIPE, text=True)
        answers = done.stdout.splitlines()
        if done.returncode != 0 or len(answers) != len(lines):
            raise GateFailure(f"the judge of the defaults answers {len(answers)} of {len(lines)} lines")
        return answers

    # One setting of each program at least: a file that lacks what its program needs answers nothing.
    page = (
        "| Key | Default |\n|---|---|\n| `placement.ticket_fanout`, `large_ticket_fanout` | 3, {} (at most 64) |\n"
        "| `artifact_storage.origin.part_bytes` | 0 = 16 MiB |\n| `collector.interval_secs` | 600: a pass |\n\n"
        "| Flag | Default |\n|---|---|\n| `interval_secs` | 5 |\n"
    )
    good, held = default_violations(stated_defaults([("x.md", page.format("8"))]), judge)
    wrong, _ = default_violations(stated_defaults([("x.md", page.format("9"))]), judge)
    nobody = "| Key | Default |\n|---|---|\n| `operations.made_up_secs` | 5 |\n"
    unknown, _ = default_violations(stated_defaults([("docs/operations/x.md", nobody)]), judge)
    if good or held != 5 or wrong != ["x.md:3 says 9 for `placement.large_ticket_fanout`"] or len(unknown) != 1:
        raise GateFailure(f"the check of the defaults reads its planted pages as {good}, {held}, {wrong} and {unknown}")
    docs = text_files(["docs"])
    stated = stated_defaults([(os.path.relpath(p, ROOT), read(p)) for p in docs if p.endswith(".md")])
    bad, held = default_violations(stated, judge)
    print(f"  {held} of {len(stated)} stated defaults are the default of a program's file")
    if bad:
        raise GateFailure("a page and the programs' files differ: " + "; ".join(bad))


# Which crate serves an operation of a contract: by the document, and by the credential it names in the
# internal one.
CONTRACT_SERVERS = {
    ("public", None): "agentrun-cp-api",
    ("e2b", None): "agentrun-cp-e2b",
    ("internal", "internalBearer"): "agentrun-cp-store",
    ("internal", "nodeControl"): "agentrun-node-api",
    ("internal", None): "agentrun-cp-api",
}
# The crates that serve a contract's routes, and the documents they serve them from.
ROUTE_CRATES = {
    "agentrun-cp-api": ("public", "internal"),
    "agentrun-cp-e2b": ("e2b",),
    "agentrun-cp-store": ("internal",),
    "agentrun-node-api": ("public", "internal"),
}
# Served and in no contract, each with its reason. A line goes when its route does.
ROUTES_WITHOUT_CONTRACT = {
    ("agentrun-cp-api", "GET", "/healthz"): "a probe",
    ("agentrun-cp-api", "GET", "/readyz"): "a probe",
    ("agentrun-cp-store", "GET", "/healthz"): "a probe",
    ("agentrun-cp-store", "GET", "/readyz"): "a probe",
    ("agentrun-node-api", "GET", "/livez"): "a probe",
    ("agentrun-node-api", "GET", "/readyz"): "a probe",
    ("agentrun-node-api", "GET", "/metrics"): "the scrape of a node, behind its control token",
    ("agentrun-node-api", "GET", "/v1/info"): "the operator's own route of one node, behind the admin token",
    ("agentrun-node-api", "POST", "/v1/drain"): "the operator's own route of one node, behind the admin token",
    ("agentrun-node-api", "DELETE", "/v1/drain"): "the operator's own route of one node, behind the admin token",
    ("agentrun-node-api", "PUT", "/v1/templates/{}"): "the operator's own route of one node, behind the admin token",
    ("agentrun-node-api", "POST", "/v1/templates/{}/startup"): "the operator's own route of one node, behind the admin token",
    ("agentrun-cp-e2b", "ANY", "/sandboxes/metrics"): "refused: the team metrics of the E2B client",
}


def contract_operations(text):
    """The operations of a contract: (method, path with `{}` for each parameter, verb after the last
    one, credential). The documents are written in one fixed form."""
    found, path = [], None
    for line in text.split("\n"):
        if line == "components:":
            break
        if m := re.fullmatch(r"  (/\S*):", line):
            path = m.group(1)
        elif m := re.fullmatch(r"    (get|put|post|patch|delete):", line):
            bare, _, verb = path.rpartition("}:") if "}:" in path else (path, "", "")
            shape = re.sub(r"\{[^}]*\}", "{}", bare + ("}" if verb else ""))
            found.append([m.group(1).upper(), shape, verb, None])
        elif (m := re.fullmatch(r"        - \{(\w+): \[\]\}", line)) and found:
            found[-1][3] = m.group(1)
    return [tuple(f) for f in found]


def served_routes(files):
    """The routes that a crate's sources declare: (method, path with `{}`), and the verbs it names."""
    texts = [text for _, text in files]
    consts = dict(m for t in texts for m in re.findall(r'const (\w+): &str = "(/[^"]*)"', t))
    served = set()
    for text in texts:
        for m in re.finditer(r'\b(GET|PUT|POST|PATCH|DELETE) "(/[^"]+)"', text):
            served.add((m.group(1), m.group(2)))
        for m in re.finditer(r"\.route\(\s*", text):
            depth, end = 1, m.end()
            while depth and end < len(text):
                depth += {"(": 1, ")": -1}.get(text[end], 0)
                end += 1
            call = text[m.end() : end - 1]
            if call == "path, methods" and any("routes! {" in t for t in texts):
                continue  # The store's router walks its table, whose lines are read above.
            if named := re.match(r"(\w+)::(\w+)\.path\(\)", call):
                arm = re.search(rf'\b{named.group(1)}::{named.group(2)}\b[^"]*=> "(/[^"]*)"', "\n".join(texts))
                path = arm and arm.group(1)
            elif quoted := re.match(r'"(/[^"]*)"', call):
                path = quoted.group(1)
            else:
                path = consts.get(re.match(r"\w*", call).group(0))
            if path is None:
                raise GateFailure(f"a route's path does not read: {call[:80]!r}")
            for method in re.findall(r"\b(get|put|post|patch|delete|any)(?:::<[^>]*>)?\(", call.partition(",")[2]):
                served.add((method.upper(), path))
    return {(method, re.sub(r"\{[^*}][^}]*\}", "{}", path)) for method, path in served}


def route_violations(contracts, crates, allowed):
    """`contracts`: document -> operations; `crates`: crate -> (its routes, its source). An operation
    with no handler, a verb no handler knows, and a route no contract names."""
    bad = []
    for document, operations in contracts.items():
        for method, shape, verb, credential in operations:
            crate = CONTRACT_SERVERS.get((document, credential)) or CONTRACT_SERVERS[(document, None)]
            routes, source = crates[crate]
            name = f"{method} {shape}{':' + verb if verb else ''}"
            if (method, shape) not in routes:
                bad.append(f"{crate} serves no {name} of {document}.yaml")
            elif verb and f'"{verb}"' not in source:
                bad.append(f"{crate} knows no verb of {name} of {document}.yaml")
    for crate, (routes, _) in crates.items():
        shapes = {(m, s) for document in ROUTE_CRATES[crate] for m, s, _, _ in contracts[document]}
        for method, path in sorted(routes):
            if (crate, method, path) in allowed:
                continue
            stem = path.partition("{*")[0]
            known = any(
                (method in ("ANY", m)) and (s == path or ("{*" in path and s.startswith(stem))) for m, s in shapes
            )
            if not known:
                bad.append(f"{crate} serves {method} {path}, which no contract names")
    for crate, method, path in allowed:
        if crate in crates and (method, path) not in crates[crate][0]:
            bad.append(f"{crate} serves {method} {path} no more: its line is left over")
    return bad


def gate_contract_routes():
    spec = "paths:\n  /v1/a/{id}:go:\n    post:\n        - {tenantBearer: []}\n  /v1/b:\n    get:\ncomponents:\n"
    code = 'Router::new().route("/v1/a/{target}", post(act::<D>)).route(B, get(b));\nconst B: &str = "/v1/b";\nmatch v { "go" => x }'
    empty = {"public": [], "internal": [], "e2b": []}

    def planted(spec, code):
        crates = {c: (set(), "") for c in ROUTE_CRATES}
        crates["agentrun-cp-api"] = (served_routes([("x.rs", code)]), code)
        return ({**empty, "public": contract_operations(spec)}, crates, {})

    if found := route_violations(*planted(spec, code)):
        raise GateFailure(f"the contract routes check refuses a sound router: {found}")
    prove(route_violations, planted(spec.replace("/v1/b", "/v1/c"), code), "contract routes (a path nobody serves)")
    prove(route_violations, planted(spec.replace("get:", "put:"), code), "contract routes (a method nobody serves)")
    prove(route_violations, planted(spec.replace(":go:", ":stop:"), code), "contract routes (a verb nobody knows)")
    prove(route_violations, planted(spec, code + '\nr.route("/v1/z", get(z))'), "contract routes (a route in no contract)")
    contracts = {
        name: contract_operations(read(os.path.join(ROOT, "specs", "openapi", f"{name}.yaml"))) for name in ("public", "internal", "e2b")
    }
    crates = {}
    for name in ROUTE_CRATES:
        files = [(p, read(p)) for p in rust_files(os.path.join(workspace()[name].dir, "src"), include_tests=False)]
        crates[name] = (served_routes(files), "\n".join(text for _, text in files))
    bad = route_violations(contracts, crates, ROUTES_WITHOUT_CONTRACT)
    if bad:
        raise GateFailure("; ".join(bad))


# The processes that call the store, the nodes and the API servers over their internal routes.
PATH_CALLERS = ("agentrun-cp-api", "agentrun-cp-admin", "agentrun-cp-collector")


def peer_path_violations(files):
    """A path of an internal route written into a string that a value formats: a value that holds
    `?` or `#` moves the caller's tenant out of the query."""
    bad = []
    for path, text in files:
        for m in re.finditer(r'(?:format|write)!\s*\([^"]*"[^"]*/internal/v1[^"]*"', text):
            if "{" in m.group(0):
                bad.append(f"{path}:{text.count(chr(10), 0, m.start()) + 1}")
    return bad


def gate_peer_paths():
    prove(peer_path_violations, ([("x.rs", 'let p = format!("/internal/v1/artifacts/{id}?reader={}", t);')],), "peer paths")
    prove(peer_path_violations, ([("x.rs", 'let u = format!(\n    "{}/internal/v1/x", base);')],), "peer paths")
    files = []
    for name in PATH_CALLERS:
        crate = workspace().get(name)
        if crate:
            files += [(p, read(p)) for p in rust_files(os.path.join(crate.dir, "src"), include_tests=False)]
    bad = peer_path_violations(files)
    if bad:
        raise GateFailure("a peer's path is written with format! (build it with InternalPath): " + ", ".join(bad))


TIME_HINT_ALLOWED = {"agentrun-identity"}
# Whether a node table is new enough to prove that a sandbox has no node: it chooses between "absent"
# and "ask again".
TIME_HINT_READER = os.path.join("crates", "control-plane", "api", "src", "registry.rs")


def time_hint_violations(files):
    return [p for p, text in files if re.search(r"\btime_hint_ms\s*\(", text)]


def gate_launch_and_time_hints():
    prove(time_hint_violations, ([("x.rs", "let t = id.time_hint_ms();")],), "identifier time hints")
    files = []
    for crate in workspace().values():
        if crate.name in TIME_HINT_ALLOWED:
            continue
        files += [
            (p, read(p))
            for p in rust_files(crate.dir, include_tests=False)
            if not p.endswith(TIME_HINT_READER)
        ]
    bad = time_hint_violations(files)
    # The launch crate performs no I/O, reads no clock and spawns nothing.
    launch = workspace().get("agentrun-launch")
    if launch:
        for path in rust_files(launch.dir, include_tests=False):
            text = read(path)
            if re.search(r"std::(?:fs|net|process|thread::sleep)|SystemTime|Instant::now|tokio::", text):
                bad.append(f"{path}: the launch crate performs I/O or reads a clock")
    # An identity is derived only in agentrun-identity.
    for crate in workspace().values():
        if crate.name == "agentrun-identity":
            continue
        for path in rust_files(crate.dir, include_tests=False):
            if re.search(r"\bSharedHash\b", read(path)):
                bad.append(f"{path}: derives an identity outside agentrun-identity")
    if bad:
        raise GateFailure("; ".join(bad))


def text_files(paths):
    for top in paths:
        full = os.path.join(ROOT, top)
        if os.path.isfile(full):
            yield full
            continue
        for base, dirs, files in os.walk(full):
            dirs[:] = [d for d in dirs if d not in ("target", "node_modules", ".git")]
            for f in files:
                yield os.path.join(base, f)


# A number that stands in more than one place: what it bounds, the constant that says it (its file
# and the pattern of its value), and each other place, where every match must be that value.
RESTART_IN_CONTRACTS = r"\n    RestartApplicationRequest:\n(?:      .*\n)*? +timeout_ms: \{[^}]*maximum: (\d+)\}"
LIFE_IN_CONTRACTS = r"\b(?:idle_timeout_secs: \{|ttl_secs: \{type: \[integer, \"null\"\],)[^}]*maximum: (\d+)\}"
STARTUPS_IN_CONTRACTS = r"\bstartup(?:s|_artifacts):\n +type: array\n +maxItems: (\d+)"
SHARED_NUMBERS = [
    (
        "the longest application restart, in milliseconds",
        ("crates/control-plane/api/src/nodes.rs", r"\bAPPLICATION_RESTART_MAX: Duration = Duration::from_millis\(([\d_]+)\)"),
        [
            ("crates/control-plane/api/src/wait.rs", r"\bRESTART_MAX: Duration = Duration::from_millis\(([\d_]+)\)"),
            ("crates/runtime/node/src/entry/environment.rs", r"\bMAX_RESTART: Duration = Duration::from_millis\(([\d_]+)\)"),
            ("specs/openapi/public.yaml", RESTART_IN_CONTRACTS),
            ("specs/openapi/internal.yaml", RESTART_IN_CONTRACTS),
            ("specs/json/agent-operations.schema.json", r'"wait_ms": \{\s*"type": "integer",\s*"minimum": 100,\s*"maximum": (\d+)'),
        ],
    ),
    (
        "the longest life of a sandbox, in seconds",
        ("crates/common/domain/src/limits.rs", r"\bTTL_SECS_MAX: u64 = ([\d_]+);"),
        [
            ("specs/openapi/public.yaml", LIFE_IN_CONTRACTS),
            ("specs/openapi/internal.yaml", LIFE_IN_CONTRACTS),
            ("specs/openapi/e2b.yaml", r"\n    NewSandbox:\n(?:      .*\n)*? +timeout:\n(?:          .*\n)*? +maximum: (\d+)"),
        ],
    ),
    (
        "the startup checkpoints of a template version",
        ("crates/control-plane/store/src/logic/templates.rs", r"\bSTARTUPS_MAX: usize = ([\d_]+);"),
        [
            ("specs/openapi/public.yaml", STARTUPS_IN_CONTRACTS),
            ("specs/openapi/internal.yaml", STARTUPS_IN_CONTRACTS),
        ],
    ),
    (
        "the shortest replica period, in seconds",
        ("crates/runtime/node-api/src/mobility.rs", r"\bMIN_REPLICA_PERIOD_SECS: u64 = ([\d_]+);"),
        [("specs/openapi/internal.yaml", r"\bReplicaPeriodSecs: \{type: integer, format: int64, minimum: (\d+)\}")],
    ),
]


def unequal_numbers(rows, text_of):
    bad = []
    for what, (home, constant), places in rows:
        said = [int(n) for n in re.findall(constant, text_of(home))]
        if len(said) != 1:
            bad.append(f"{home}: the constant of {what} was not found")
            continue
        for path, pattern in places:
            found = {int(n) for n in re.findall(pattern, text_of(path))}
            if found != set(said):
                bad.append(f"{path}: {what}: {sorted(found) or 'nothing'}, and {said[0]} in {home}")
    return bad


def gate_contract_numbers():
    planted = {"home": "MAX: u64 = 1_000;", "same": "maximum: 1000", "other": "maximum: 1000, maximum: 999"}
    rows = [("x", ("home", r"MAX: u64 = ([\d_]+)"), [("same", r"maximum: (\d+)"), ("other", r"maximum: (\d+)")])]
    prove(unequal_numbers, (rows, planted.get), "contract numbers")
    if len(unequal_numbers(rows, planted.get)) != 1:
        raise GateFailure("the check of the numbers refuses equal ones")
    bad = unequal_numbers(SHARED_NUMBERS, lambda path: read(os.path.join(ROOT, path)))
    internal = read(os.path.join(ROOT, "specs/openapi/internal.yaml"))
    bad += [
        f"specs/openapi/internal.yaml: a replica period of its own ({line.strip()})"
        for line in re.findall(r"^ +replica_period_secs:.*$", internal, re.M)
        if "ReplicaPeriodSecs" not in line
    ]
    if bad:
        raise GateFailure("; ".join(bad))


def gate_fixtures():
    vectors = os.path.join(ROOT, "fixtures", "vectors")
    names = []
    for base, _dirs, files in os.walk(vectors):
        for f in files:
            names.append(os.path.relpath(os.path.join(base, f), vectors).replace(os.sep, "/"))
    corpus = []
    for path in text_files(["crates", "scripts", "specs", "sdks", "tools", "tests"]):
        try:
            corpus.append(read(path))
        except OSError:
            continue
    corpus = "\n".join(corpus)

    def unnamed(files, text):
        out = []
        for name in files:
            directory = name.split("/")[0]
            stem = name.split("/")[-1]
            if name in text or stem in text or f'"{directory}"' in text or f"{directory}/" in text:
                continue
            out.append(name)
        return out

    prove(unnamed, (["x/never.json"], "nothing"), "fixtures")
    bad = unnamed(names, corpus)
    if bad:
        raise GateFailure("fixtures no crate, script, schema or SDK names: " + ", ".join(bad))


# Built by concatenation so this script does not match its own patterns.
DOC_PATTERNS = [
    re.compile(r"(?<![A-Za-z0-9_.-])" + "docs" + r"/"),
    re.compile(
        r"\b(?:product|architecture|contracts|lifecycle|node|vmm|guest|sentry|artifacts|control-plane|security|operations|implementation|decisions|inventories|validation)/[a-z0-9/_-]+\." + "md" + r"\b"
    ),
    re.compile(r"\b(?:CP-)?" + "DR" + r"-\d+\b"),
    re.compile(r"\b" + "KP" + r"-[A-Z]+\d+\b"),
    re.compile(r"(?<![A-Za-z0-9_-])" + "M" + r"-\d{1,3}\b"),
    re.compile(r"\b(?:RNS|AAC)" + r"-\d+\b"),
]
DOC_SCOPE = ["crates", "specs", "scripts", "fixtures", "tools", "tests", "sdks", "deploy", "package.json"]


def doc_reference_violations(files):
    bad = []
    for path, text in files:
        for i, line in enumerate(text.split("\n")):
            for pattern in DOC_PATTERNS:
                m = pattern.search(line)
                if m:
                    bad.append(f"{os.path.relpath(path, ROOT)}:{i + 1}: cites a design document ({m.group(0)!r})")
    return bad


# A page names the test that pins a rule as (test `name`) or (tests `one`, `two`).
PAGE_TESTS = re.compile(r"\(tests? ((?:`\w+`(?:, | and )?)+)\)")


def missing_page_tests(pages, sources):
    known = set(re.findall(r"\bfn (\w+)\(", "\n".join(sources)))
    bad = []
    for path, text in pages:
        for i, line in enumerate(text.split("\n")):
            for mark in PAGE_TESTS.finditer(line):
                for name in re.findall(r"\w+", mark.group(1).replace(" and ", " ")):
                    if name not in known:
                        bad.append(f"{path}:{i + 1}: names a test that does not exist ({name})")
    return bad


# A row of the table of kill points: its name and the process killed. A row of the table of what
# drives them: names alone.
KILL_POINT = re.compile(r"^\| ([A-Z]+\d+) \| (?!Nothing|Crashed|As above|The |A )", re.M)
KILL_POINTS_DRIVEN = re.compile(r"^\| ((?:[A-Z]+\d+(?:, )?)+) \| (?:Nothing|Crashed|As above|The |A )", re.M)


def undriven_kill_points(text):
    """Each kill point says once what drives it, or why nothing does."""
    points = KILL_POINT.findall(text)
    said = [name for row in KILL_POINTS_DRIVEN.findall(text) for name in row.split(", ")]
    bad = [f"kill point {name} does not say what drives it" for name in points if name not in said]
    bad += [f"kill point {name} is not in the table" for name in sorted(set(said) - set(points))]
    return bad + [f"kill point {name} says twice what drives it" for name in sorted(set(said)) if said.count(name) > 1]


def gate_page_tests():
    planted = ([("x", "A rule (tests `it_holds`, `it_is_gone`).")], ["fn it_holds() {"])
    prove(missing_page_tests, planted, "page tests")
    pages = [(os.path.relpath(path, ROOT), read(path)) for path in text_files(["docs"]) if path.endswith(".md")]
    bad = missing_page_tests(pages, [read(path) for path in text_files(["crates"]) if path.endswith(".rs")])
    prove(undriven_kill_points, ("| CR1 | CP | Create |\n| CR2 | CP | Create |\n| CR1 | Crashed in a test |\n",), "kill points")
    named = [text for path, text in pages if path.endswith("fault-injection.md")]
    if not named or len(KILL_POINT.findall(named[0])) < 80:
        raise GateFailure("the table of kill points was not found")
    bad += undriven_kill_points(named[0])
    if bad:
        raise GateFailure("; ".join(bad))


# A page names a placement setting by its key, and the ones beside it in the same cell without
# the section: `placement.fill_low_percent`, `fill_high_percent`.
PLACEMENT_KEYS = re.compile(r"`placement\.(\w+)`((?:, `\w+`)*)")


def missing_placement_keys(pages, section):
    known = set(re.findall(r"^    pub (\w+):", section, re.M))
    bad = []
    for path, text in pages:
        for i, line in enumerate(text.split("\n")):
            for first, more in PLACEMENT_KEYS.findall(line):
                for key in [first, *re.findall(r"\w+", more)]:
                    if key != "proto" and key not in known:
                        bad.append(f"{path}:{i + 1}: the API server has no setting placement.{key}")
    return bad


def gate_placement_keys():
    planted = ([("x", "| `placement.domain`, `gone` |")], "    pub domain: String,")
    prove(missing_placement_keys, planted, "placement keys")
    config = read(os.path.join(ROOT, "crates/control-plane/api/src/config.rs"))
    section = config.split("pub struct PlacementSection {", 1)[1].split("\n}", 1)[0]
    pages = [(os.path.relpath(path, ROOT), read(path)) for path in text_files(["docs"]) if path.endswith(".md")]
    bad = missing_placement_keys(pages, section)
    if bad:
        raise GateFailure("; ".join(bad))


def gate_doc_references():
    gate_page_tests()
    gate_placement_keys()
    prove(doc_reference_violations, ([("x.rs", "// see " + "docs" + "/contracts/identity." + "md")],), "doc references")
    files = []
    me = os.path.abspath(__file__)
    for path in text_files(DOC_SCOPE):
        if os.path.abspath(path) == me:
            continue
        try:
            with open(path, encoding="utf-8") as handle:
                files.append((path, handle.read()))
        except (UnicodeDecodeError, OSError):
            continue
    bad = doc_reference_violations(files)
    if bad:
        raise GateFailure("; ".join(bad[:40]) + (f" (and {len(bad) - 40} more)" if len(bad) > 40 else ""))


def upstream_tools():
    sys.dont_write_bytecode = True
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import upstream

    return upstream


# A hook patch that wraps an upstream line in a new block (the line comes back re-indented), and
# one that splits an upstream line over two.
PLANTED_REWRAP = """From 0000000000000000000000000000000000000000 Mon Sep 17 00:00:00 2001
From: AgentRun <agentrun@invalid>
Subject: [PATCH] planted

---
diff --git a/src/a.rs b/src/a.rs
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,3 +1,5 @@
 fn f() {
-    run(a, b);
+    if hook() {
+        run(a, b);
+    }
 }
"""
PLANTED_SPLIT = PLANTED_REWRAP.replace(
    "+    if hook() {\n+        run(a, b);\n+    }\n", "+    run(a,\n+        b);\n+    hook();\n"
)


def gate_upstream_series():
    upstream = upstream_tools()
    prove(upstream.rewrap_problems_of_text, (PLANTED_REWRAP,), "upstream re-indent")
    prove(upstream.rewrap_problems_of_text, (PLANTED_SPLIT,), "upstream re-wrap")
    prove(upstream.kernel_message_problems, (PLANTED_REWRAP,), "kernel pin")
    with upstream.Git() as git:
        tree = upstream.TREES[0]
        base = git("rev-parse", upstream.import_of(git, tree)[0] + "^{tree}").strip()
        blob = git("hash-object", "-w", "--stdin", stdin="planted\n").strip()
        planted = git("mktree", stdin=git("ls-tree", base) + f"100644 blob {blob}\tplanted\n").strip()
        prove(lambda a, b: upstream.tree_differences(git, a, b), (base, planted), "upstream tree comparison")
    bad = upstream.check()
    if bad:
        raise GateFailure(f"{len(bad)} upstream series problems (listed above)")


def gate_upstream_tests():
    upstream = upstream_tools()
    prove(upstream.selection_problems, ("planted", ["0001-planted.patch"], []), "upstream empty suite")
    prove(
        upstream.outcome_problems,
        ("planted", "pkg filter", 0, "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured\n"),
        "upstream no-test run",
    )
    for tree in upstream.TREES:
        run([sys.executable, os.path.join(ROOT, "scripts", "upstream.py"), "test", tree])


# A drill's status check names the one code it expects: an alternation such as '200|202' would pass
# an answer that changed meaning (a pause that became asynchronous, an update that should have
# been a create).
STATUS_ALTERNATION = re.compile(r"(?m)^[^#\n]*\b(?:status_is|acc_expect)\b[^|\n]*'[0-9]{3}\|[0-9]{3}")
# The same for a range of success codes: a test of a status variable (status, code, st, http_code
# and the like) against 2*, 2??, 2[0-9][0-9], 20[0-9], ^2[0-9]{2}$ or ^2..$, or a case arm of one.
SUCCESS_RANGE = r"2(?:\*|\?\??|\.\.?|\[0-9\](?:\[0-9\]|\{2\})?|[0-9](?:\?|\.|\*|\[0-9\]))"
STATUS_RANGE = re.compile(
    r"(?m)^[^#\n]*\$\{?(?:st|[A-Za-z_]*(?:status|code)[A-Za-z_]*)\}?\"?[ \t]*(?:==|!=|=~|=)[ \t]*[\"']?\^?\(?"
    + SUCCESS_RANGE
    + r"|^[ \t]*\(?(?:[0-9]{3}[ \t]*\|[ \t]*)*"
    + SUCCESS_RANGE
    + r"[ \t]*[|)]"
)


def shell_violations(files):
    bad = []
    for path, text in files:
        if re.search(r"(?m)^[^#]*\b(?:sort|join)\b", text) and "LC_ALL=C" not in text:
            bad.append(f"{path}: sorts or joins without exporting LC_ALL=C")
        for match in STATUS_ALTERNATION.finditer(text):
            line = text.count("\n", 0, match.start()) + 1
            bad.append(f"{path}:{line}: an expected status names more than one code")
        for match in STATUS_RANGE.finditer(text):
            line = text.count("\n", 0, match.start()) + 1
            bad.append(f"{path}:{line}: a status is tested against a range of success codes, not the one it expects")
    return bad


# What a sourced scripts/acceptance-env.sh must never default: naming one chooses a node to measure,
# a drill's variant or the busybox a tools drive is built with, and a runner that exports one empty
# ("none") must find it empty in every drill it starts. The kit's paths are named only where the
# kit holds them.
ACCEPTANCE_ENV = os.path.join(ROOT, "scripts", "acceptance-env.sh")
ENV_CHOICES = (
    "AGENTRUN_CONFIG", "AGENTRUN_ENDPOINT", "AGENTRUN_DATA_DIR", "AGENTRUN_ARTIFACT_ROOT",
    "AGENTRUN_ADMIN_TOKEN_FILE", "AGENTRUN_CONTROL_TOKEN_FILE", "AGENTRUN_TENANT_TOKEN_FILE",
    "AGENTRUN_CLOUD_HYPERVISOR", "AGENTRUN_CLOUD_HYPERVISOR_KERNEL", "AGENTRUN_BUSYBOX",
    "AGENTRUN_PROBE_V4", "AGENTRUN_PROBE_V6", "AGENTRUN_DNS_RESOLVER",
)
ENV_KIT = (
    ("AGENTRUN_FIRECRACKER", ("bin", "firecracker")), ("AGENTRUN_KERNEL", ("kernels", "vmlinux")),
    ("AGENTRUN_TOOLS", ("tools.img",)), ("AGENTRUN_ROOTFS", ("rootfs.ext4",)),
)


def sourced_env(env_file, environment):
    """The keys of ENV_CHOICES and ENV_KIT that a bash holds once it sources env_file."""
    keys = list(ENV_CHOICES) + [key for key, _ in ENV_KIT]
    script = 'source "$1" || exit 1; shift; for k in "$@"; do [[ -n "${!k+set}" ]] && printf "%s=%s\\n" "$k" "${!k}"; done; exit 0'
    result = subprocess.run(
        ["bash", "-c", script, "acceptance-env", env_file, *keys],
        env=environment, capture_output=True, text=True, check=False,
    )
    if result.returncode != 0:
        raise GateFailure(f"sourcing {env_file} exited {result.returncode}: {result.stderr.strip()[-400:]}")
    return dict(line.split("=", 1) for line in result.stdout.splitlines())


def env_default_problems(env_file):
    problems = []
    with tempfile.TemporaryDirectory() as tmp:
        kit = os.path.join(tmp, "kit")
        os.mkdir(kit)
        profile = os.path.join(tmp, "profile.env")
        base = {"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "AGENTRUN_KIT": kit, "AGENTRUN_ENV_FILE": profile}
        open(profile, "w").close()
        held = sourced_env(env_file, base)
        problems += [f"with nothing named and an empty kit, sourcing sets {k}={v!r}" for k, v in held.items()]
        with open(profile, "w") as handle:
            handle.write("AGENTRUN_CONFIG=/profile/node.toml\nAGENTRUN_BUSYBOX=/profile/busybox\n")
        held = sourced_env(env_file, dict(base, AGENTRUN_CONFIG=""))
        if held.get("AGENTRUN_CONFIG") != "":
            problems.append(f"a node file exported empty reads {held.get('AGENTRUN_CONFIG')!r} once sourced")
        if held.get("AGENTRUN_BUSYBOX") != "/profile/busybox":
            problems.append(f"the profile's busybox reads {held.get('AGENTRUN_BUSYBOX')!r} once sourced")
        open(profile, "w").close()
        os.mkdir(os.path.join(kit, "bin"))
        open(os.path.join(kit, "bin", "firecracker"), "w").close()
        held = sourced_env(env_file, dict(base, AGENTRUN_TOOLS="/caller/tools.img"))
        expected = {"AGENTRUN_FIRECRACKER": os.path.join(kit, "bin", "firecracker"), "AGENTRUN_TOOLS": "/caller/tools.img"}
        if held != expected:
            problems.append(f"a kit holding only its Firecracker, with a tools drive named, sources {held}, not {expected}")
    return problems


def planted_env_default():
    """acceptance-env.sh with a default for a running node's file: the check must report it."""
    text = read(ACCEPTANCE_ENV)
    anchor = "unset -f _acc_env_profile\n"
    if anchor not in text:
        raise GateFailure(f"{os.path.relpath(ACCEPTANCE_ENV, ROOT)} no longer reads its profile where the planted check expects")
    with tempfile.TemporaryDirectory() as tmp:
        planted = os.path.join(tmp, "acceptance-env.sh")
        with open(planted, "w") as handle:
            handle.write(text.replace(anchor, anchor + ': "${AGENTRUN_CONFIG:=/etc/agentrun/node.toml}"\n', 1))
        return env_default_problems(planted)


def gate_shell():
    prove(shell_violations, ([("x.sh", "ls | sort\n")],), "shell")
    prove(shell_violations, ([("x.sh", "status_is \"a pause\" '200|202' \"${s}\"\n")],), "shell status")
    for planted in (
        '[[ "${code}" == 2* ]] || exit 1\n',
        "  if [[ ${status} != 2[0-9][0-9] ]]; then\n",
        '[[ "${http_code}" =~ ^20[0-9]$ ]]\n',
        '[[ $st =~ ^2[0-9]{2}$ ]]\n',
        "    2?? | 404 | 410) ended=1 ;;\n",
        "    404 | 2*) ended=1 ;;\n",
    ):
        prove(shell_violations, ([("x.sh", planted)],), f"shell status range ({planted.strip()})")
    for exact in ('[[ "${code}" == 200 ]] || exit 1\n', "    200 | 404 | 410) ended=1 ;;\n", "# == 2*\n"):
        if shell_violations([("x.sh", exact)]):
            raise GateFailure(f"the shell status range check reports an exact code: {exact.strip()}")
    scripts = [p for p in text_files(["scripts", "tools", "tests", "deploy"]) if p.endswith(".sh")]
    for path in scripts:
        run(["bash", "-n", path])
    bad = shell_violations([(p, read(p)) for p in scripts])
    prove(planted_env_default, (), "sourced acceptance defaults")
    bad += [f"{os.path.relpath(ACCEPTANCE_ENV, ROOT)}: {problem}" for problem in env_default_problems(ACCEPTANCE_ENV)]
    if bad:
        raise GateFailure("; ".join(bad))


# The drill steps that AgentRun cannot take yet: scripts/unported-steps.tsv, read by
# scripts/drill-verdict.sh. A row names a drill, a step and the open issue that says what is missing.
UNPORTED_CALL = re.compile(r'\bacc_unported "((?:[^"\\]|\\.)*)"')
SHELL_VALUE = re.compile(r"\$\{(?:[^{}]|\{[^{}]*\})*\}|\$[A-Za-z0-9_@]+")


def unported_rows(text):
    return [line.split("\t") for line in text.splitlines() if line and not line.startswith("#")]


def unported_problems(table, scripts, issues):
    """What is wrong with the list: `scripts` maps a script's name to its text and `issues` an
    issue's number to its status."""
    bad = []
    whole = "\n".join(scripts.values()).replace('\\"', '"')
    listed = set()
    for row in unported_rows(table):
        if len(row) != 3:
            bad.append(f"a row holds {len(row)} columns, not drill, step and issue: {row}")
            continue
        drill, step, issue = row
        listed.add(step)
        if drill != "any" and drill not in scripts:
            bad.append(f"{step!r}: {drill} is no script")
        if issues.get(issue) not in ("open", "in-progress"):
            bad.append(f"{step!r}: issue {issue or '(none)'} is {issues.get(issue, 'absent')}, not open")
        words = [part.strip() for part in step.split("*") if part.strip()]
        if not words or any(part not in whole for part in words):
            bad.append(f"{step!r}: no drill names this step")
    for name, text in scripts.items():
        for call in UNPORTED_CALL.findall(text):
            step = SHELL_VALUE.sub("*", call.replace('\\"', '"'))
            if re.search("[A-Za-z]", step) and step not in listed:
                bad.append(f"{name}: {step!r} is not on the list")
    return bad


def issue_status():
    status = {}
    for path in text_files(["issues"]):
        number = re.match(r"(\d{4})-.*\.md$", os.path.basename(path))
        state = re.search(r"(?m)^status: *(\S+)", read(path))
        if number and state:
            status[number.group(1)] = state.group(1)
    return status


def gate_bench_compare():
    """The comparison of benches sees a planted tenth, claims nothing within the noise, and refuses one
    tree for two."""
    run([sys.executable, os.path.join("scripts", "bench-compare.test.py")], capture=True)


def gate_drill_steps():
    script = {"drill": 'acc_unported "$1: a move is seen" "no counter"\n'}
    row = "drill\t*: a move is seen\t0001\n"
    if unported_problems(row, script, {"0001": "open"}):
        raise GateFailure("the drill step check reports a sound list")
    prove(unported_problems, (row, script, {"0001": "closed"}), "a listed step whose issue is closed")
    prove(unported_problems, (row, script, {}), "a listed step without an issue")
    prove(unported_problems, (row, {"drill": "true\n"}, {"0001": "open"}), "a listed step no drill names")
    prove(unported_problems, ("", script, {"0001": "open"}), "a step missing from the list")
    scripts = {os.path.basename(p)[:-3]: read(p) for p in text_files(["scripts"]) if p.endswith(".sh")}
    scripts.pop("drill-verdict")
    bad = unported_problems(read(os.path.join(ROOT, "scripts", "unported-steps.tsv")), scripts, issue_status())
    if bad:
        raise GateFailure("; ".join(bad))
    run([sys.executable, os.path.join("scripts", "drill-verdict.test.py")], capture=True)
    run([sys.executable, os.path.join("scripts", "drill-checks.test.py")], capture=True)
    run([sys.executable, os.path.join("scripts", "guest-rest.test.py")], capture=True)
    run([sys.executable, os.path.join("scripts", "pvm-lib.test.py")], capture=True)
    run([sys.executable, os.path.join("scripts", "pvm-acceptance.test.py")], capture=True)
    run([sys.executable, os.path.join("scripts", "replica-writer.test.py")], capture=True)
    run([sys.executable, os.path.join("scripts", "regression.test.py")], capture=True)
    run([sys.executable, os.path.join("scripts", "seed-sweep.test.py")], capture=True)
    run([sys.executable, os.path.join("scripts", "e2b-candidate.test.py")], capture=True)
    run([sys.executable, os.path.join("scripts", "aio-business-images.test.py")], capture=True)
    run([sys.executable, os.path.join("scripts", "replay-recordings.test.py")], capture=True)


# The script-side copies of the sentry's design lists: the same entries in the same order. Their
# headers may differ (a copy names no design page). Spelled by concatenation, as DOC_PATTERNS is.
SENTRY_DESIGN = os.path.join(ROOT, "do" + "cs", "sentry")
SENTRY_LISTS = [
    ("known-failures/gvisor-syscalls.tsv", "scripts/sentry-syscall-tests/known-failures.tsv"),
    ("known-failures/runtimes.tsv", "scripts/sentry-runtime-tests/known-failures.tsv"),
    ("census/known-differences.tsv", "scripts/sentry-census/known-differences.tsv"),
    ("bench-cases.toml", "scripts/sentry-perf/cases.toml"),
]
CENSUS_WORKLOADS = "census/workloads.tsv"
CENSUS_SCRIPTS = os.path.join("scripts", "sentry-census", "w")


def list_entries(text):
    return [line for line in text.splitlines() if line.strip() and not line.startswith("#")]


def list_differences(design, copy, name):
    """The first difference of a copy's entries from the design's, as one problem, or none."""
    want, got = list_entries(design), list_entries(copy)
    if want == got:
        return []
    i = next((i for i, (a, b) in enumerate(zip(want, got)) if a != b), min(len(want), len(got)))
    mine = got[i] if i < len(got) else "nothing"
    theirs = want[i] if i < len(want) else "nothing"
    return [
        f"{name}: {len(got)} entries, the design's {len(want)}; "
        f"entry {i + 1} is '{mine[:120]}', the design's '{theirs[:120]}'"
    ]


def census_header(text):
    head = next((line[len("# census:"):] for line in text.splitlines() if line.startswith("# census:")), "")
    kv = dict(w.split("=", 1) for w in head.split() if "=" in w)
    return (kv.get("user", "1000"), kv.get("modes", "native,sentry"),
            "output" if kv.get("compare") == "output" else "status",
            kv.get("usage", "-"), kv.get("net", "no"), kv.get("binds", "-"))


def workload_differences(table, scripts):
    """table: the design's workload table; scripts: {name: text} of the census's workloads."""
    bad, rows = [], {}
    for line in table.splitlines():
        fields = line.split("\t")
        if not line.strip() or line.startswith("#") or fields[0] == "workload":
            continue
        if len(fields) < 7:
            bad.append(f"{CENSUS_WORKLOADS}: the row of {fields[0]} has {len(fields)} columns, not 8")
            continue
        rows[fields[0]] = tuple(fields[1:7])
    for name in sorted(set(rows) - set(scripts)):
        bad.append(f"{CENSUS_WORKLOADS} names {name}, which {CENSUS_SCRIPTS} holds no script of")
    for name in sorted(set(scripts) - set(rows)):
        bad.append(f"{CENSUS_SCRIPTS}/{name}.sh has no row in {CENSUS_WORKLOADS}")
    for name in sorted(set(rows) & set(scripts)):
        got = census_header(scripts[name])
        if got != rows[name]:
            bad.append(f"{CENSUS_SCRIPTS}/{name}.sh: its header reads {' '.join(got)}, the design's row {' '.join(rows[name])}")
    return bad


def gate_sentry_lists():
    prove(list_differences, ("a\tb\n", "# a comment\na\tc\n", "planted"), "sentry lists")
    prove(workload_differences, ("w\t1000\tnative,sentry\toutput\t-\tno\t-\tplanted\n", {"w": "# census: user=root\n"}),
          "census headers")
    bad = []
    for design, copy in SENTRY_LISTS:
        try:
            bad += list_differences(read_strict(os.path.join(SENTRY_DESIGN, design)), read_strict(os.path.join(ROOT, copy)), copy)
        except OSError as error:
            bad.append(f"{copy}: {error.strerror}: {error.filename}")
    scripts = {}
    directory = os.path.join(ROOT, CENSUS_SCRIPTS)
    if os.path.isdir(directory):
        for f in sorted(os.listdir(directory)):
            if f.endswith(".sh"):
                scripts[f[: -len(".sh")]] = read(os.path.join(directory, f))
    try:
        bad += workload_differences(read_strict(os.path.join(SENTRY_DESIGN, CENSUS_WORKLOADS)), scripts)
    except OSError as error:
        bad.append(f"{error.strerror}: {error.filename}")
    if bad:
        raise GateFailure("; ".join(bad[:20]) + (f" (and {len(bad) - 20} more)" if len(bad) > 20 else ""))


def read_strict(path):
    with open(path, encoding="utf-8") as handle:
        return handle.read()


# Each call that the sentry's call table registers is made by the census's mount-rule matrix or
# exempted with a reason; the check is its own script.
VIEW_MATRIX = os.path.join(ROOT, "scripts", "check-sentry-view-matrix.py")
PLANTED_TABLE = "fn register(t: &mut CallTable) { for n in [nr::OPEN, other] { t.refuse(n, Errno::EPERM); } }"


def gate_view_matrix():
    if not os.path.isfile(VIEW_MATRIX):
        raise GateFailure(f"{os.path.relpath(VIEW_MATRIX, ROOT)} is missing")
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location("view_matrix", VIEW_MATRIX)
    check = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(check)
    prove(lambda text: check.registered(text, "planted.rs")[1], (PLANTED_TABLE,), "view matrix")
    run([sys.executable, VIEW_MATRIX])


def gate_clippy():
    run(["cargo", "clippy", "--workspace", "--all-targets", "--all-features", "--locked", "--", "-D", "warnings"])


MUSL_TARGETS = ("x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl")
PURE_RUNTIME = ("agentrun-cow", "agentrun-layer-codec", "agentrun-node-channel")
GUEST_AGENTS = ("agentrun-linux-agent",)


# The musl release a cross compiler's C library is built from, where a target's closure compiles
# C and the host has no musl compiler for that architecture: its version and archive digest.
MUSL_RELEASE = "1.2.5"
MUSL_SHA256 = "a9a118bbe84d8764da0ea0d28b3ab3fae8477fc7e4085d90102b8596fc7c75e4"
# Where its archive is fetched from, in order: upstream's one host is often out of reach of a CI
# runner. The pinned digest says that a mirror's file is upstream's.
MUSL_SOURCES = (
    f"https://musl.libc.org/releases/musl-{MUSL_RELEASE}.tar.gz",
    f"https://sources.buildroot.net/musl/musl-{MUSL_RELEASE}.tar.gz",
    f"https://deb.debian.org/debian/pool/main/m/musl/musl_{MUSL_RELEASE}.orig.tar.gz",
)


def host_arch():
    import platform

    machine = platform.machine().lower()
    return {"arm64": "aarch64", "amd64": "x86_64"}.get(machine, machine)


def compiles_c(target, args):
    """Whether the packages' closure for `target` builds C: a build script names the `cc` crate."""
    out = run(
        ["cargo", "tree", "--locked", "--target", target, "-e", "normal,build", "--prefix", "none", "--format", "{p}"]
        + args,
        capture=True,
    )
    return any(line.split(" ")[0] == "cc" for line in out.splitlines())


def sha256_of(path):
    import hashlib

    digest = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def fetch_pinned(urls, sha256, path):
    """Fetches the file with the digest `sha256` to `path` from the first of `urls` that serves it;
    each is asked twice before the gate fails."""
    import http.client
    import shutil
    import urllib.request

    partial = path + ".partial"
    failures = []
    for url in urls * 2:
        print(f"  fetching {url}", flush=True)
        try:
            with urllib.request.urlopen(url, timeout=20) as response, open(partial, "wb") as out:
                shutil.copyfileobj(response, out)
        except (OSError, http.client.HTTPException) as error:
            failures.append(f"{url}: {error}")
            continue
        if sha256_of(partial) == sha256:
            os.replace(partial, path)
            return
        os.remove(partial)
        failures.append(f"{url}: not the file with the pinned digest")
    raise GateFailure(f"{os.path.basename(path)} was not fetched:\n    " + "\n    ".join(failures))


def cached_musl(arch, cross):
    """musl for `arch` built with the GNU cross compiler `cross`gcc, installed once under the cache
    (`$XDG_CACHE_HOME/agentrun/musl`); answers its prefix, whose `bin/musl-gcc` wraps the cross
    compiler with musl's headers, start files and library."""
    import tarfile

    cache = os.path.join(os.environ.get("XDG_CACHE_HOME") or os.path.expanduser("~/.cache"), "agentrun", "musl")
    prefix = os.path.join(cache, f"{MUSL_RELEASE}-{arch}")
    if os.path.exists(os.path.join(prefix, "bin", "musl-gcc")):
        return prefix
    os.makedirs(cache, exist_ok=True)
    archive = os.path.join(cache, f"musl-{MUSL_RELEASE}.tar.gz")
    if not os.path.exists(archive) or sha256_of(archive) != MUSL_SHA256:
        fetch_pinned(MUSL_SOURCES, MUSL_SHA256, archive)
    with tempfile.TemporaryDirectory(dir=cache) as work:
        with tarfile.open(archive) as tar:
            if hasattr(tarfile, "data_filter"):
                tar.extractall(work, filter="data")
            else:
                tar.extractall(work)
        source = os.path.join(work, f"musl-{MUSL_RELEASE}")
        staging = os.path.join(work, "staging")
        run(
            ["./configure", f"--target={arch}-linux-musl", f"--prefix={prefix}", "--disable-shared"],
            cwd=source,
            capture=True,
            env=dict(ENV, CROSS_COMPILE=cross, CC=cross + "gcc"),
        )
        run(["make", f"-j{os.cpu_count() or 2}"], cwd=source, capture=True)
        run(["make", "install", f"DESTDIR={staging}"], cwd=source, capture=True)
        # The wrapper names the final prefix: install beside it, then move into place whole.
        os.replace(staging + prefix, prefix)
    return prefix


def musl_compiler(target):
    """The variables naming `target`'s musl C compiler: none where the caller set `CC_<target>`;
    else `<arch>-linux-musl-gcc` on PATH, or `musl-gcc` (musl-tools) for the host's own
    architecture; else, on Linux with the GNU cross compiler `<arch>-linux-gnu-gcc`, musl built
    with it into the cache, and its archiver. On aarch64 with them, the C flags its atomics need."""
    arch = target.split("-")[0]
    key = target.replace("-", "_")
    # GCC's aarch64 libgcc calls glibc's `__getauxval` from its outline atomics, which musl does
    # not define: C that uses atomics (jemalloc's) fails to link unless they are inline.
    flags = {f"CFLAGS_{key}": "-mno-outline-atomics"} if arch == "aarch64" else {}
    if os.environ.get(f"CC_{key}"):
        return {}
    candidates = [f"{arch}-linux-musl-gcc"] + (["musl-gcc"] if arch == host_arch() else [])
    for cc in candidates:
        if have(cc):
            return dict(flags, **{f"CC_{key}": cc})
    cross = f"{arch}-linux-gnu-"
    if sys.platform != "linux" or not have(cross + "gcc"):
        raise GateFailure(
            f"{target}'s closure compiles C and this host has no musl C compiler for it: install "
            f"{' or '.join(candidates)}, or {cross}gcc to build one from musl {MUSL_RELEASE}, or set CC_{key}"
        )
    prefix = cached_musl(arch, cross)
    found = dict(flags, **{f"CC_{key}": os.path.join(prefix, "bin", "musl-gcc")})
    if have(cross + "ar"):
        found[f"AR_{key}"] = cross + "ar"
    return found


def in_linux_shell(gate):
    """Runs `gate` of this script through AGENTRUN_LINUX_SHELL (a command prefix that runs a command
    on a Linux host where this repository is at the same path), in a target directory of that
    host's own (AGENTRUN_LINUX_TARGET_DIR there, else a cache directory), so its build never
    mixes with this host's."""
    import shlex

    prefix = shlex.split(os.environ["AGENTRUN_LINUX_SHELL"])
    command = (
        f"cd {shlex.quote(ROOT)} && exec env -u AGENTRUN_LINUX_SHELL "
        'CARGO_TARGET_DIR="${AGENTRUN_LINUX_TARGET_DIR:-$HOME/.cache/agentrun/verify-target}" '
        f"python3 scripts/verify.py --only {shlex.quote(gate)}"
    )
    print(f"  through AGENTRUN_LINUX_SHELL: {command}", flush=True)
    if subprocess.run(prefix + ["bash", "-lc", command], env=ENV).returncode != 0:
        raise GateFailure(f"the {gate} gate failed through AGENTRUN_LINUX_SHELL")


def gate_musl():
    ws = workspace()
    packages = [p for p in PURE_RUNTIME + GUEST_AGENTS if p in ws]
    if not packages:
        raise GateFailure("no crate to cross-check")
    args = []
    for p in packages:
        args += ["-p", p]
    compilers = {}
    for target in MUSL_TARGETS:
        if not compiles_c(target, args):
            continue
        try:
            compilers[target] = musl_compiler(target)
        except GateFailure:
            # A host with no musl C compiler (a bare Mac) runs the gate on its Linux shell.
            if sys.platform != "linux" and os.environ.get("AGENTRUN_LINUX_SHELL"):
                in_linux_shell("musl")
                return
            raise
    for target in MUSL_TARGETS:
        env = dict(ENV)
        if target in compilers:
            found = compilers[target]
            env.update(found)
            named = ", ".join(f"{k}={v}" for k, v in found.items()) or "the caller's CC"
            print(f"  {target}: the closure compiles C with {named}")
        else:
            print(f"  {target}: the closure compiles no C")
        run(["cargo", "check", "--locked", "--target", target] + args, env=env)
        run(["cargo", "clippy", "--locked", "--target", target] + args + ["--", "-D", "warnings"], env=env)


def filesystem_type(path):
    """The type of the filesystem `path` is on (`ext4`, `tmpfs`, `apfs`): the mount with the
    longest mount point above it, the last mounted where two share one; `unknown` where no mount
    table reads."""
    path = os.path.realpath(path)
    mounts = []
    try:
        if sys.platform == "linux":
            with open("/proc/self/mountinfo", encoding="utf-8", errors="replace") as handle:
                for line in handle:
                    fields, _, rest = line.partition(" - ")
                    point = fields.split()[4].replace("\\040", " ")
                    mounts.append((point, rest.split()[0]))
        else:
            out = subprocess.run(["mount"], stdout=subprocess.PIPE, text=True, check=True).stdout
            for line in out.splitlines():
                found = re.match(r".* on (.+) \(([^,)]+)", line)
                if found:
                    mounts.append((found.group(1), found.group(2)))
    except (OSError, IndexError, subprocess.CalledProcessError):
        return "unknown"
    best = ("", "unknown")
    for point, kind in mounts:
        inside = path == point or path.startswith(point.rstrip("/") + "/")
        if inside and len(point) >= len(best[0]):
            best = (point, kind)
    return best[1]


def scratch_filesystem():
    """Where the tests' scratch files go and its filesystem: a tmpfs one maps no extents, and the
    tests that need them make their scratch directories elsewhere."""
    scratch = tempfile.gettempdir()
    return f"TMPDIR {scratch} is on {filesystem_type(scratch)}"


def test_failures(out):
    """What `cargo test --no-fail-fast` printed of each failed test, wherever in the run it was."""
    sections = re.findall(r"^failures:\n\n(---- .*?)^test result: FAILED", out, re.M | re.S)
    return "\n".join([section[-8000:] for section in sections] + [out[-4000:]])


def room_for_open_files():
    """The tests of one program run side by side, each with stores of its own: together they hold
    more files open than the 1,024 a Linux shell starts with. The processes under test raise their
    own bound; a test program does not."""
    soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
    wanted = OPEN_FILES if hard == resource.RLIM_INFINITY else min(OPEN_FILES, hard)
    if soft != resource.RLIM_INFINITY and soft < wanted:
        resource.setrlimit(resource.RLIMIT_NOFILE, (wanted, hard))
        soft = wanted
    return f"open files: {'unlimited' if soft == resource.RLIM_INFINITY else soft}"


def gate_tests():
    print(f"  {scratch_filesystem()}", flush=True)
    print(f"  {room_for_open_files()}", flush=True)
    # The acceptance scenario of the pinned E2B SDK runs the environment the conformance gate
    # runs: built once, and named to the tests.
    python = e2b_sdk_python()
    print(f"  AGENTRUN_E2B_SDK_PYTHON={python}", flush=True)
    out = run(
        ["cargo", "test", "--workspace", "--locked", "--no-fail-fast"],
        capture=True,
        env=dict(ENV, AGENTRUN_E2B_SDK_PYTHON=python),
        excerpt=test_failures,
    )
    print("\n".join(line for line in out.splitlines() if line.startswith("test result:")))
    passed = sum(int(m) for m in re.findall(r"test result: ok\. (\d+) passed", out))
    if passed == 0:
        raise GateFailure("the test suite ran no test")
    print(f"  {passed} tests passed")


def postgres_tools():
    """The directory of initdb and pg_ctl: on PATH, else the newest Homebrew or Debian install."""
    import glob
    from shutil import which

    if which("initdb") and which("pg_ctl"):
        return os.path.dirname(which("pg_ctl"))
    candidates = []
    for pattern in (
        "/opt/homebrew/opt/postgresql@*/bin",
        "/usr/local/opt/postgresql@*/bin",
        "/usr/lib/postgresql/*/bin",
    ):
        for path in glob.glob(pattern):
            version = re.search(r"(\d+)", path.split("postgresql")[-1])
            if version and os.path.exists(os.path.join(path, "initdb")):
                candidates.append((int(version.group(1)), path))
    if not candidates:
        raise GateFailure("PostgreSQL is not installed (no initdb and pg_ctl on PATH or in a known prefix)")
    return max(candidates)[1]


def free_port():
    import socket

    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


STORE_NOT_RUN = "names no PostgreSQL database"


def postgres_account():
    """The account the PostgreSQL run takes: the caller's own, unless it is root, which initdb and
    the server refuse; then the unprivileged account AGENTRUN_TEST_POSTGRES_ACCOUNT names (default
    `postgres`, the account a distribution's package makes)."""
    if os.geteuid() != 0:
        return None
    import pwd
    from shutil import which

    name = os.environ.get("AGENTRUN_TEST_POSTGRES_ACCOUNT", "postgres")
    try:
        account = pwd.getpwnam(name)
    except KeyError:
        raise GateFailure(f"run as root, the PostgreSQL run needs an unprivileged account: {name} does not exist (AGENTRUN_TEST_POSTGRES_ACCOUNT names another)")
    if account.pw_uid == 0:
        raise GateFailure(f"run as root, the PostgreSQL run needs an unprivileged account: {name} is root")
    if not which("runuser"):
        raise GateFailure("run as root, the PostgreSQL run takes an unprivileged account with runuser, which is not installed")
    return account


def as_account(account, cmd):
    """`cmd` run as `account`, or as the caller where it is None."""
    return cmd if account is None else ["runuser", "-u", account.pw_name, "--", *cmd]


def store_test_binaries(output):
    """The test executables a `cargo test --no-run --message-format=json` built, and the programs that they start."""
    binaries, programs = [], []
    for line in output.splitlines():
        if not line.startswith("{"):
            continue
        try:
            message = json.loads(line)
        except ValueError:
            continue
        if message.get("reason") == "compiler-artifact" and message.get("executable"):
            (binaries if message.get("profile", {}).get("test") else programs).append(message["executable"])
    return binaries, programs


def store_postgres_problems(output):
    """The PostgreSQL run fails where a test reports that it did not reach the database, or none ran."""
    bad = []
    if STORE_NOT_RUN in output:
        bad.append("a store test did not run on PostgreSQL")
    passed = sum(int(m) for m in re.findall(r"test result: ok\. (\d+) passed", output))
    if passed == 0:
        bad.append("the store suite ran no test on PostgreSQL")
    return bad


def gate_store_postgres():
    import shutil

    prove(store_postgres_problems, ("test result: ok. 0 passed; 0 failed\n",), "store on PostgreSQL")
    prove(store_postgres_problems, (f"x: not run: AGENTRUN_TEST_POSTGRES_URL {STORE_NOT_RUN}\ntest result: ok. 1 passed\n",), "store on PostgreSQL")
    built = '{"reason":"compiler-artifact","executable":"/t/routes-1","profile":{"test":true}}\n{"reason":"compiler-artifact","executable":"/t/agentrund","profile":{"test":false}}\n   Compiling x\n'
    if store_test_binaries(built) != (["/t/routes-1"], ["/t/agentrund"]):
        raise GateFailure("the store's test executables are not read from cargo's messages")
    tools = postgres_tools()
    account = postgres_account()
    scratch = tempfile.mkdtemp(prefix="agentrun-store-postgres-")
    data = os.path.join(scratch, "data")
    port = free_port()
    if account is not None:
        # The account owns the scratch directory: the cluster, its log and the tests' own
        # temporary files are its.
        os.chown(scratch, account.pw_uid, account.pw_gid)
    try:
        run(as_account(account, [os.path.join(tools, "initdb"), "-D", data, "-U", "agentrun", "--auth=trust", "-E", "UTF8", "--locale=C", "--no-sync"]), capture=True)
        options = f"-p {port} -k '' -c listen_addresses=127.0.0.1 -c max_connections=500 -c fsync=off -c synchronous_commit=off -c full_page_writes=off"
        run(as_account(account, [os.path.join(tools, "pg_ctl"), "-D", data, "-l", os.path.join(scratch, "server.log"), "-o", options, "-w", "start"]), capture=True)
        try:
            variables = {
                "AGENTRUN_TEST_POSTGRES_URL": f"postgresql://agentrun@127.0.0.1:{port}/postgres",
                # The TLS transport's test starts a server of its own, with TLS, from the same install.
                "AGENTRUN_TEST_POSTGRES_BIN": tools,
            }
            # Every test of the store, each harness in a schema of its own, one test at a time: on
            # PostgreSQL a reader's horizon is one below its snapshot's xmin, which any transaction
            # of the cluster holds back, so a test that reads its own write must not share the
            # cluster with another test's open transaction.
            arguments = ["--nocapture", "--test-threads=1"]
            suites = [
                (["-p", "agentrun-cp-store", "--tests"], []),
                # A simulated run must do on PostgreSQL what it does on SQLite.
                (["-p", "agentrun-cp-sim", "--lib"], ["on_postgresql"]),
            ]
            # The bench of the store's calls starts a server of its own, which refuses to run as the
            # superuser: the two databases must accept and refuse the same calls.
            bench = (["-p", "agentrun-bench", "--test", "control"], ["both_databases"])
            out = ""
            if account is None:
                for target, names in [*suites, bench]:
                    out += run(["cargo", "test", "--locked", *target, *names, "--", *arguments], capture=True, env=dict(ENV, **variables))
            else:
                # Built by the caller, run by the account, which reaches neither the toolchain nor
                # the target directory: each test executable is copied where it can read it, and so
                # is each program that a test starts, which looks for it under Cargo's name first.
                tests = os.path.join(scratch, "tests")
                temporary = os.path.join(scratch, "tmp")
                os.mkdir(tests, 0o755)
                os.mkdir(temporary, 0o700)
                os.chown(temporary, account.pw_uid, account.pw_gid)
                variables["TMPDIR"] = temporary
                setting = [f"{name}={value}" for name, value in variables.items()]
                for target, names in suites:
                    built = run(["cargo", "test", "--locked", *target, "--no-run", "--message-format=json"], capture=True)
                    binaries, programs = store_test_binaries(built)
                    if not binaries:
                        raise GateFailure(f"cargo built no test executable of {' '.join(target)}")
                    for program in programs:
                        copy = shutil.copy(program, tests)
                        os.chmod(copy, 0o755)
                        setting.append(f"CARGO_BIN_EXE_{os.path.basename(program)}={copy}")
                    for binary in binaries:
                        copy = shutil.copy(binary, tests)
                        os.chmod(copy, 0o755)
                        out += run(as_account(account, ["env", *setting, copy, *names, *arguments]), cwd=scratch, capture=True)
                # It runs the bench's own program out of the target directory.
                print("  not run as root: the bench of the store's calls on both databases")
        finally:
            subprocess.run(as_account(account, [os.path.join(tools, "pg_ctl"), "-D", data, "-m", "fast", "-w", "stop"]), env=ENV, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
    print("\n".join(line for line in out.splitlines() if line.startswith("test result:")))
    bad = store_postgres_problems(out)
    if bad:
        raise GateFailure("; ".join(bad))
    passed = sum(int(m) for m in re.findall(r"test result: ok\. (\d+) passed", out))
    print(f"  {passed} store tests passed on PostgreSQL")


E2B_CONFORMANCE = os.path.join(ROOT, "crates", "control-plane", "e2b", "conformance")
# The qualified release of the Python SDK, and the newest one that has to pass as well.
E2B_REQUIREMENTS = ("requirements.txt", "requirements-newest.txt")
# The suite against the simulated target: the cases that run there, and those that need a guest or a volume. The
# numbers are exact, so a case that is lost, or that a target quietly stops being able to serve, is seen.
E2B_CASES = (56, 41)
E2B_COUNT = re.compile(r"^e2b conformance: (\d+) of (\d+) cases passed \((\d+) skipped", re.M)
# The JavaScript SDK takes the same cases; those that are the cell's own rather than an SDK's it leaves to the Python one.
E2B_JS_CASES = (56, 16)
E2B_JS_COUNT = re.compile(r"^e2b js conformance: (\d+) of (\d+) cases passed \((\d+) skipped", re.M)


def e2b_requirements(text):
    """The requirements of `text`: each name with its version and its digests."""
    lines = re.sub(r"\\\n", " ", re.sub(r"(?m)^#.*\n", "", text)).splitlines()
    return [(line.split()[0], re.findall(r"--hash=sha256:([0-9a-f]{64})(?:\s|$)", line)) for line in lines if line.strip()]


def e2b_pin_problems(text):
    """Whatever would let a release in that nobody has seen: a version or a digest that is not stated."""
    pins = e2b_requirements(text)
    bad = [f"{name}: no exact version" for name, _ in pins if not re.fullmatch(r"[\w.-]+==[\w.]+", name)]
    bad += [f"{name}: no digest" for name, digests in pins if not digests]
    if sum(name.startswith("e2b==") for name, _ in pins) != 1:
        bad.append("not one release of the E2B SDK")
    return bad


def e2b_count_problems(output, cases, count=E2B_COUNT):
    counts = count.findall(output)
    if not counts:
        return ["the E2B SDK suite reported no count: it did not run"]
    passed, ran, skipped = (int(n) for n in counts[-1])
    if (ran, skipped) != cases:
        return [f"the E2B SDK suite ran {ran} cases and skipped {skipped}, not {cases[0]} and {cases[1]}"]
    if passed != ran:
        return [f"{ran - passed} of {ran} E2B SDK cases failed"]
    return []


def e2b_sdk_python(requirements=E2B_REQUIREMENTS[0]):
    """A virtual environment outside the repository with a pinned release of the SDK and its dependency closure,
    each checked by its digest before anything is installed; built once, rebuilt when a pin changes."""
    import shutil

    path = os.path.join(E2B_CONFORMANCE, requirements)
    wanted = read(path)
    bad = e2b_pin_problems(wanted)
    if bad:
        raise GateFailure(f"{requirements}: " + "; ".join(bad))
    release = next(name.removeprefix("e2b==") for name, _ in e2b_requirements(wanted) if name.startswith("e2b=="))
    base = os.environ.get("AGENTRUN_E2B_SDK_CACHE") or os.path.join(
        os.environ.get("XDG_CACHE_HOME") or os.path.join(os.path.expanduser("~"), ".cache"), "agentrun", "e2b-sdk"
    )
    venv = os.path.join(base, release, "venv")
    python = os.path.join(venv, "bin", "python")
    stamp = os.path.join(venv, ".agentrun-installed")
    if os.path.exists(python) and os.path.exists(stamp) and read(stamp) == wanted:
        return python
    shutil.rmtree(venv, ignore_errors=True)
    run([sys.executable, "-m", "venv", venv])
    pip = [python, "-m", "pip", "--disable-pip-version-check", "--quiet"]
    run(pip + ["install", "--no-deps", "--require-hashes", "--only-binary=:all:", "-r", path])
    # The pinned list is the whole closure: nothing the SDK needs is missing.
    run(pip + ["check"])
    with open(stamp, "w", encoding="utf-8") as handle:
        handle.write(wanted)
    return python


def e2b_sdk_javascript():
    """A directory outside the repository whose node_modules holds the pinned JavaScript SDK and its closure, each
    package checked by the digest in the lock file; no package runs a script of its own."""
    import shutil

    base = os.environ.get("AGENTRUN_E2B_SDK_CACHE") or os.path.join(
        os.environ.get("XDG_CACHE_HOME") or os.path.join(os.path.expanduser("~"), ".cache"), "agentrun", "e2b-sdk"
    )
    pins = os.path.join(ROOT, "crates", "control-plane", "e2b", "conformance", "js")
    release = json.loads(read(os.path.join(pins, "package.json")))["dependencies"]["e2b"]
    home = os.path.join(base, f"js-{release}")
    stamp = os.path.join(home, ".agentrun-installed")
    wanted = read(os.path.join(pins, "package-lock.json"))
    if os.path.exists(stamp) and read(stamp) == wanted:
        return home
    shutil.rmtree(home, ignore_errors=True)
    os.makedirs(home)
    for name in ("package.json", "package-lock.json"):
        shutil.copy(os.path.join(pins, name), home)
    run(["npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund", "--silent"], cwd=home)
    with open(stamp, "w", encoding="utf-8") as handle:
        handle.write(wanted)
    return home


def e2b_suites(**sdk):
    """What the suites of the SDKs that `sdk` names said against the simulated target, and their exit status."""
    printable = "cargo test --locked -p agentrun-cp-e2b --test sdk -- --nocapture"
    print(f"  $ {' '.join(f'{name}={value}' for name, value in sdk.items())} {printable}", flush=True)
    result = subprocess.run(
        printable.split(), cwd=ROOT, env=dict(ENV, **sdk), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True
    )
    output = result.stdout
    print("\n".join(line for line in output.splitlines() if re.match(r"(ok   |skip |FAIL |e2b (js )?conformance:|refused:)", line)))
    if result.returncode != 0:
        print(output[-8000:])
    return output, [f"`{printable}` exited {result.returncode}"] if result.returncode != 0 else []


def gate_e2b_conformance():
    digest = "--hash=sha256:" + "0" * 64
    for label, planted in {
        "without a digest": f"e2b==1.0 {digest}\nh2==4.0\n",
        "with a range": f"e2b==1.0 {digest}\nh2>=4.0 {digest}\n",
        "without the SDK": f"h2==4.0 {digest}\n",
    }.items():
        prove(e2b_pin_problems, (planted,), f"E2B SDK requirements {label}")
    ran, skipped = E2B_CASES
    for label, counts in {
        "no case": (0, 0, 0),
        "a failed case": (ran - 1, ran, skipped),
        "a lost case": (ran - 1, ran - 1, skipped),
        "a case skipped": (ran - 1, ran - 1, skipped + 1),
    }.items():
        line = "e2b conformance: {} of {} cases passed ({} skipped; e2b==0)\n".format(*counts)
        prove(e2b_count_problems, (line, E2B_CASES), f"E2B SDK suite, {label}")
        prove(e2b_count_problems, (line, E2B_JS_CASES, E2B_JS_COUNT), f"E2B JavaScript SDK suite, {label}")
    qualified, newest = (e2b_sdk_python(requirements) for requirements in E2B_REQUIREMENTS)
    output, exited = e2b_suites(AGENTRUN_E2B_SDK_PYTHON=qualified, AGENTRUN_E2B_SDK_JS=e2b_sdk_javascript())
    bad = e2b_count_problems(output, E2B_CASES)
    bad += [f"JavaScript: {problem}" for problem in e2b_count_problems(output, E2B_JS_CASES, E2B_JS_COUNT)]
    bad = bad or exited
    # Who installs the SDK today gets a release like this one.
    output, exited = e2b_suites(AGENTRUN_E2B_SDK_PYTHON=newest, AGENTRUN_E2B_SDK_CANDIDATE="1")
    bad += [f"the newest release: {problem}" for problem in e2b_count_problems(output, E2B_CASES) or exited]
    if bad:
        raise GateFailure("; ".join(bad))


def gate_formats_differential():
    script = os.path.join(ROOT, "tests", "interop", "overlaybd", "reader-independent.sh")
    if not os.path.exists(script):
        raise GateFailure("the OverlayBD conformance corpus has no reader-independent runner")
    run(["bash", script])


SQL_TEXT = re.compile(r"\b(?:SELECT\s+[\w*,\s]+\s+FROM|INSERT\s+INTO|CREATE\s+(?:TABLE|INDEX)|DELETE\s+FROM|UPDATE\s+\w+\s+SET)\b")


def sql_violations(files):
    return [p for p, text in files if SQL_TEXT.search(text)]


def gate_persistence_boundaries():
    prove(sql_violations, ([("x.rs", 'conn.execute("INSERT INTO t VALUES (1)")')],), "SQL confinement")
    files = []
    for crate in workspace().values():
        if crate.name in SQL_HOMES:
            continue
        files += [(p, read(p)) for p in rust_files(crate.dir, include_tests=False)]
    bad = sql_violations(files)
    if bad:
        raise GateFailure("SQL text outside the stores' backend modules: " + ", ".join(bad))


def gate_deployment_configurations():
    deploy = os.path.join(ROOT, "deploy")
    if not os.path.isdir(deploy):
        print("  no deployment configuration exists yet")
        return
    # The operator's manifest tests parse every file under deploy/, check that each kustomization
    # names files that exist, and parse each binary's flags with that binary's own parser.
    # The node's units under deploy/systemd: the daemon's tests parse each unit, check every
    # ExecStart with the binary's own parser, and compare the host files with what setup installs.
    # The ingress's own test reads its example, its manifest's configuration and its unit.
    out = run(["cargo", "test", "--locked", "-p", "agentrun-cp-operator", "--lib", "manifests"], capture=True)
    for filter_ in ("units", "setup"):
        out += run(["cargo", "test", "--locked", "-p", "agentrun-daemon", "--lib", filter_], capture=True)
    for package in ("dp-ingress", "cp-api", "cp-store", "cp-admin", "cp-collector", "cp-operator"):
        out += run(
            ["cargo", "test", "--locked", "-p", f"agentrun-{package}", "--test", "deploy_example"], capture=True
        )
    passed = sum(int(m) for m in re.findall(r"test result: ok\. (\d+) passed", out))
    if passed == 0:
        raise GateFailure("the deployment configuration tests ran no test")
    print(f"  {passed} deployment configuration tests passed")


# The most times longer a check of a remembered ticket may take beside 63 others than alone, once the
# processors are shared out. Checks that wait for one another take as many times longer as the host
# has processors, and a hosted runner has four.
MOST_DISTURBANCE = "2.5"


def gate_thread_scaling():
    """Threads that check tickets do not wait for one another. The build does not matter to the ratio:
    it is the one the tests left."""
    cmd = ["cargo", "run", "--locked", "--quiet", "-p", "agentrun-bench", "--bin", "agentrun-bench-ticket-verify"]
    cases = ["--cases", "remembered,one,forgotten", "--threads", "1,64", "--cell-ms", "300", "--rounds", "5"]
    out = run([*cmd, "--", *cases, "--most-disturbance", MOST_DISTURBANCE], capture=True)
    for case in json.loads(out[out.index("{") : out.rindex("}") + 1])["cells"]:
        print(f"  {case['case']}, {case['threads']} threads: {min(case['ns']):,.0f} ns")


# The operator documentation: the area of the design that says how an operator runs AgentRun.
OPERATOR_DOCS = os.path.join(ROOT, "do" + "cs", "operations")
BINARY_NAME = re.compile(r"agentrun(?:d|-[a-z0-9]+(?:-[a-z0-9]+)*)?")
SPAN = re.compile(r"`([^`\n]+)`")
# A form a table qualifies with "(or flags)": a binary configured by its flags may lack it.
FORM = re.compile(r"`([^`\n]+)`(\s*\(or flags\))?")


def documented_commands(files):
    """(where, binary, words, optional) for each command the operator documentation shows.

    A code span whose first word is a binary name and that has more words is a command. A row of a
    command-line table (a first cell of binary names only) names binaries that must exist, and each
    code span of its other cells is a form every one of those binaries takes; a form followed by
    "(or flags)" is optional for a binary configured by its flags.
    """
    out = []
    for path, text in files:
        for number, line in enumerate(text.split("\n"), 1):
            where = f"{os.path.relpath(path, ROOT)}:{number}"
            cells = line.split("|")
            if line.startswith("|") and len(cells) >= 4:
                named = SPAN.findall(cells[1])
                if named and all(BINARY_NAME.fullmatch(n) for n in named):
                    forms = [(f.split(), bool(q)) for f, q in FORM.findall("|".join(cells[2:]))]
                    for binary in named:
                        out.append((where, binary, [], False))
                        out += [(where, binary, form, optional) for form, optional in forms]
                    continue
            for span in SPAN.findall(line):
                words = span.split()
                if len(words) >= 2 and BINARY_NAME.fullmatch(words[0]):
                    out.append((where, words[0], words[1:], False))
    return out


def command_problems(commands, accepts):
    """`accepts(binary, subcommand, word)` is None where the binary does not exist, else whether it
    takes the word (an option, or with no subcommand a subcommand)."""
    bad = []
    for where, binary, words, optional in commands:
        if accepts(binary, None, None) is None:
            bad.append(f"{where}: `{binary}` names no binary of the workspace")
            continue
        if optional and not all(accepts(binary, None, w) for w in words if w.startswith("-")):
            continue
        subcommand = None
        for i, word in enumerate(words):
            if word.startswith("-"):
                option = word.split("=", 1)[0]
                if not accepts(binary, subcommand, option):
                    form = " ".join(words)
                    bad.append(f"{where}: `{binary} {form}`: {binary} takes no option {option}")
            elif i == 0 and re.fullmatch(r"[a-z][a-z0-9-]*", word):
                if not accepts(binary, None, word):
                    bad.append(f"{where}: `{binary} {' '.join(words)}`: {binary} has no subcommand {word}")
                subcommand = word
    return bad


def binary_help(path, subcommand):
    args = [path] + ([subcommand] if subcommand else []) + ["--help"]
    try:
        result = subprocess.run(
            args,
            cwd=ROOT,
            env=dict(ENV, RUST_LOG="off"),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            timeout=30,
        )
    except (subprocess.TimeoutExpired, OSError):
        return ""
    return result.stdout


def gate_doc_commands():
    planted = [
        ("x.md", "| `agentrund` | `--config FILE`; `--no-such-flag`; `--other` (or flags) |\n\nRun `agentrun-nothing --check`.\n")
    ]
    prove(
        lambda files: command_problems(
            documented_commands(files),
            lambda b, _s, w: None if b != "agentrund" else (w is None or w == "--config"),
        ),
        (planted,),
        "documented commands",
    )
    files = [(p, read(p)) for p in text_files([os.path.relpath(OPERATOR_DOCS, ROOT)]) if p.endswith(".md")]
    if not files:
        raise GateFailure("the operator documentation has no page")
    commands = documented_commands(files)
    if not commands:
        raise GateFailure("the operator documentation shows no command")
    ws = workspace()
    owners = {t["name"]: c for c in ws.values() for t in c.targets if "bin" in t["kind"]}
    wanted = sorted({b for _w, b, _words, _o in commands if b in owners})
    packages = sorted({owners[b].name for b in wanted})
    args = []
    for p in packages:
        args += ["-p", p]
    run(["cargo", "build", "--locked", "--bins"] + args, capture=True)
    meta = json.loads(run(["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"], capture=True))
    target_dir = meta["target_directory"]
    helps, sources = {}, {}

    def accepts(binary, subcommand, word):
        crate = owners.get(binary)
        if crate is None:
            return None
        if word is None:
            return True
        key = (binary, subcommand)
        if key not in helps:
            helps[key] = binary_help(os.path.join(target_dir, "debug", binary), subcommand)
        if crate.name not in sources:
            sources[crate.name] = crate_sources(crate)["prod"]
        tokens = set(re.findall(r"-{1,2}[A-Za-z0-9][A-Za-z0-9-]*|[a-z][a-z0-9-]*", helps[key]))
        return word in tokens or f'"{word}"' in sources[crate.name]

    bad = command_problems(commands, accepts)
    print(f"  {len(commands)} documented commands and forms of {len(wanted)} binaries")
    if bad:
        raise GateFailure("; ".join(bad))


def gate_cargo_deny():
    if not have("cargo-deny"):
        raise GateFailure("cargo-deny is not installed")
    run(["cargo", "deny", "check"])


GATES = [
    ("contracts", gate_contracts),
    ("format", gate_format),
    ("crate-names", gate_crate_names),
    ("dependency-policy", gate_dependency_policy),
    ("unused-dependencies", gate_unused_dependencies),
    ("anyhow-boundary", gate_anyhow_boundary),
    ("code-rules", gate_code_rules),
    ("metrics-text", gate_metrics_text),
    ("drill-metrics", gate_drill_metrics),
    ("documented-metrics", gate_documented_metrics),
    ("drill-logs", gate_drill_logs),
    ("documented-settings", gate_documented_settings),
    ("settings-read", gate_settings_read),
    ("documented-defaults", gate_documented_defaults),
    ("contract-routes", gate_contract_routes),
    ("peer-paths", gate_peer_paths),
    ("launch-and-time-hints", gate_launch_and_time_hints),
    ("contract-numbers", gate_contract_numbers),
    ("fixtures", gate_fixtures),
    ("doc-references", gate_doc_references),
    ("upstream-series", gate_upstream_series),
    ("upstream-tests", gate_upstream_tests),
    ("shell", gate_shell),
    ("drill-steps", gate_drill_steps),
    ("bench-compare", gate_bench_compare),
    ("sentry-lists", gate_sentry_lists),
    ("view-matrix", gate_view_matrix),
    ("clippy", gate_clippy),
    ("musl", gate_musl),
    ("tests", gate_tests),
    ("store-postgres", gate_store_postgres),
    ("e2b-conformance", gate_e2b_conformance),
    ("formats-differential", gate_formats_differential),
    ("persistence-boundaries", gate_persistence_boundaries),
    ("deployment-configurations", gate_deployment_configurations),
    ("thread-scaling", gate_thread_scaling),
    ("doc-commands", gate_doc_commands),
    ("cargo-deny", gate_cargo_deny),
]


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--skip", default=os.environ.get("AGENTRUN_VERIFY_SKIP", ""))
    parser.add_argument("--only", default="")
    parser.add_argument("--list", action="store_true")
    args = parser.parse_args()
    names = [n for n, _ in GATES]
    if args.list:
        for n in names:
            print(n + (" (skippable)" if n in SKIPPABLE else ""))
        return 0
    skip = [s for s in args.skip.split(",") if s]
    for s in skip:
        if s not in SKIPPABLE:
            print(f"refused: {s!r} is not a skippable gate (skippable: {', '.join(SKIPPABLE)})")
            return 2
    only = [s for s in args.only.split(",") if s]
    for s in only:
        if s not in names:
            print(f"refused: {s!r} is not a gate")
            return 2

    not_run = []
    for i, (name, gate) in enumerate(GATES):
        if only and name not in only:
            not_run.append(name)
            continue
        if name in skip:
            print(f"SKIP {name}")
            not_run.append(name)
            continue
        print(f"==> {name}", flush=True)
        try:
            gate()
        except GateFailure as failure:
            print(f"FAIL {name}: {failure}")
            not_run += [n for n, _ in GATES[i + 1 :]]
            print("not run: " + (", ".join(not_run) if not_run else "none"))
            return 1
        print(f"ok   {name}")
    print("not run: " + (", ".join(not_run) if not_run else "none"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
