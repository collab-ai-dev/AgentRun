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
import json
import os
import re
import subprocess
import sys
import tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SKIPPABLE = ("cargo-deny", "e2b-conformance", "doc-commands", "store-postgres")
ENV = dict(os.environ, LC_ALL="C")


class GateFailure(Exception):
    pass


def run(cmd, cwd=ROOT, capture=False, env=None):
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
            print(result.stdout[-8000:])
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


def gate_contracts():
    if not os.path.exists(os.path.join(ROOT, "package.json")):
        raise GateFailure("package.json is missing: the code generation toolchain is not set up")
    if not have("npm"):
        raise GateFailure("npm is not installed")
    run(["npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund"])
    scripts = json.loads(read(os.path.join(ROOT, "package.json"))).get("scripts", {})
    for script in ("check:codegen", "check:spec-routes", "check:generated-typescript"):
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


TIME_HINT_ALLOWED = {"agentrun-identity"}


def time_hint_violations(files):
    return [p for p, text in files if re.search(r"\btime_hint_ms\s*\(", text)]


def gate_launch_and_time_hints():
    prove(time_hint_violations, ([("x.rs", "let t = id.time_hint_ms();")],), "identifier time hints")
    files = []
    for crate in workspace().values():
        if crate.name in TIME_HINT_ALLOWED:
            continue
        files += [(p, read(p)) for p in rust_files(crate.dir, include_tests=False)]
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


def gate_doc_references():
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


def gate_upstream_series():
    upstream = os.path.join(ROOT, "upstream")
    if not os.path.isdir(upstream):
        print("  no upstream subtree is imported yet")
        return
    raise GateFailure("upstream/ exists but its series check is not written yet")


def gate_upstream_tests():
    if not os.path.isdir(os.path.join(ROOT, "upstream")):
        print("  no upstream subtree is imported yet")
        return
    raise GateFailure("upstream tests need a Linux host with /dev/kvm; this gate has no runner yet")


def shell_violations(files):
    bad = []
    for path, text in files:
        if re.search(r"(?m)^[^#]*\b(?:sort|join)\b", text) and "LC_ALL=C" not in text:
            bad.append(f"{path}: sorts or joins without exporting LC_ALL=C")
    return bad


def gate_shell():
    prove(shell_violations, ([("x.sh", "ls | sort\n")],), "shell")
    scripts = [p for p in text_files(["scripts", "tools", "tests", "deploy"]) if p.endswith(".sh")]
    for path in scripts:
        run(["bash", "-n", path])
    bad = shell_violations([(p, read(p)) for p in scripts])
    if bad:
        raise GateFailure("; ".join(bad))


def gate_clippy():
    run(["cargo", "clippy", "--workspace", "--all-targets", "--all-features", "--locked", "--", "-D", "warnings"])


MUSL_TARGETS = ("x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl")
PURE_RUNTIME = ("agentrun-cow", "agentrun-layer-codec", "agentrun-node-channel")
GUEST_AGENTS = ("agentrun-linux-agent",)


def gate_musl():
    ws = workspace()
    packages = [p for p in PURE_RUNTIME + GUEST_AGENTS if p in ws]
    if not packages:
        raise GateFailure("no crate to cross-check")
    args = []
    for p in packages:
        args += ["-p", p]
    for target in MUSL_TARGETS:
        run(["cargo", "check", "--locked", "--target", target] + args)
        run(["cargo", "clippy", "--locked", "--target", target] + args + ["--", "-D", "warnings"])


def gate_tests():
    out = run(["cargo", "test", "--workspace", "--locked"], capture=True)
    print("\n".join(line for line in out.splitlines() if line.startswith("test result:")))
    passed = sum(int(m) for m in re.findall(r"test result: ok\. (\d+) passed", out))
    if passed == 0:
        raise GateFailure("the test suite ran no test")
    print(f"  {passed} tests passed")


def gate_store_postgres():
    raise GateFailure("no control store exists yet: this suite has no test to run (skip it with --skip store-postgres)")


def gate_e2b_conformance():
    raise GateFailure("the E2B facade does not exist yet (skip it with --skip e2b-conformance)")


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
    out = run(["cargo", "test", "--locked", "-p", "agentrun-cp-operator", "--lib", "manifests"], capture=True)
    for filter_ in ("units", "setup"):
        out += run(["cargo", "test", "--locked", "-p", "agentrun-daemon", "--lib", filter_], capture=True)
    passed = sum(int(m) for m in re.findall(r"test result: ok\. (\d+) passed", out))
    if passed == 0:
        raise GateFailure("the deployment configuration tests ran no test")
    print(f"  {passed} deployment configuration tests passed")


def gate_doc_commands():
    raise GateFailure("no operator documentation exists yet (skip it with --skip doc-commands)")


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
    ("launch-and-time-hints", gate_launch_and_time_hints),
    ("fixtures", gate_fixtures),
    ("doc-references", gate_doc_references),
    ("upstream-series", gate_upstream_series),
    ("upstream-tests", gate_upstream_tests),
    ("shell", gate_shell),
    ("clippy", gate_clippy),
    ("musl", gate_musl),
    ("tests", gate_tests),
    ("store-postgres", gate_store_postgres),
    ("e2b-conformance", gate_e2b_conformance),
    ("formats-differential", gate_formats_differential),
    ("persistence-boundaries", gate_persistence_boundaries),
    ("deployment-configurations", gate_deployment_configurations),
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
