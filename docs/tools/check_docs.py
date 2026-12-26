#!/usr/bin/env python3
"""Check the AgentRun design directory against its documentation standard (docs/AGENTS.md).

Standard library only. Exit status 0 when every check passes, 1 otherwise.

Usage:
    python3 docs/tools/check_docs.py [--docs DIR] [--source SANDBOX_LAB_DIR] [--quiet]

Checks on every Markdown page:
  - links: every relative link names an existing file, and every #anchor exists in its target;
  - headers: an H1, then a `| Field | Value |` table with Status, Scope and Owner area; a normative
    page also has Depends on; Status says that the design is implemented here (STATUS_SENTENCE);
  - size: a page above 1,500 lines fails; above 1,200 warns;
  - language: no letters outside the Latin script;
  - machine paths: no absolute path of one machine;
  - provenance: a normative page holds no sandbox-lab path, symbol, commit or record ID;
  - inventories: every row of an inventory table ends with a link that resolves;
  - mandatory capabilities: none of the four is excluded;
  - glossary: no term is defined twice.
With --source, when the sandbox-lab tree is readable:
  - every decision record ID appears in inventories/decisions.md;
  - every patch file of the series appears in inventories/patches.md;
  - every invariant ID appears in inventories/invariants.md;
  - every workspace package appears in inventories/capabilities.md.
"""
import argparse
import json
import os
import re
import sys
import unicodedata

WARN_LINES = 1200
MAX_LINES = 1500
STATUS_SENTENCE = "target design, implemented in this repository; known gaps are open in `issues/`"

# Directories and files where sandbox-lab references are allowed.
PROVENANCE_ALLOWED = ("inventories/", "decisions/", "provenance.md")

# Patterns that identify a sandbox-lab reference in a normative page.
SANDBOX_LAB_PATTERNS = [
    (re.compile(r"(?<![A-Za-z0-9-])(?:CP-)?DR-\d+\b"), "decision record ID"),
    (re.compile(r"\b(?:RNS|AAC)-\d+\b"), "design-local record ID"),
    (re.compile(r"\b(?:issue|issues|design|bug)\s+\d{3}\b", re.I), "issue or design number"),
    (re.compile(r"`[0-9a-f]{9,40}`"), "commit hash"),
    (re.compile(r"\bcrates/(?:common|runtime|control-plane|data-plane|guest|vmm|tools|sentry)/"), "sandbox-lab crate path"),
    (re.compile(r"\bdocs/(?:architecture|issues|design|research|guides)/"), "sandbox-lab docs path"),
    (re.compile(r"\bthird_party/"), "sandbox-lab third_party path"),
    (re.compile(r"\bspecs/[a-z-]+\.(?:yaml|proto|rs|json)\b"), "sandbox-lab spec path"),
    (re.compile(r"\bsandboxlet\b"), "sandbox-lab binary name"),
    (re.compile(r"\bsandbox-(?:cp|dp|vmm)-[a-z-]+\b"), "sandbox-lab crate name"),
    (re.compile(r"\bg-agent\b|\bg-sentry\b"), "sandbox-lab binary name"),
]

MACHINE_PATH = re.compile(r"(?:/Users/[A-Za-z0-9._-]+/|/home/[a-z][a-z0-9._-]*/|[A-Za-z]:\\\\|/private/tmp/)")

LINK = re.compile(r"(?<!!)\[[^\]]*\]\(([^)\s]+)\)")
HEADING = re.compile(r"^(#{1,6})\s+(.*?)\s*#*\s*$")

# A row is one of the four mandatory capabilities when its capability cell starts with its name.
# A row that names an extension of one (for example "An extension of the macOS desktop: ...") is not.
MANDATORY = [
    ("sentry", re.compile(r"^(?:the )?`?sentry\b(?!-oci)", re.I)),
    ("sentry-oci", re.compile(r"^(?:the )?`?sentry-oci\b", re.I)),
    ("macOS guests", re.compile(r"^(?:the )?macos guests?\b", re.I)),
    ("desktop gateway", re.compile(r"^(?:the )?(?:browser )?desktop gateway\b", re.I)),
    ("Kubernetes operator", re.compile(r"^(?:the )?kubernetes operator\b", re.I)),
]


def slugify(text):
    """GitHub's anchor rule: lower case, drop punctuation except hyphens and spaces, spaces to hyphens."""
    text = re.sub(r"`([^`]*)`", r"\1", text)
    text = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", text)
    text = text.strip().lower()
    out = []
    for ch in text:
        if ch.isalnum() or ch in "-_":
            out.append(ch)
        elif ch == " ":
            out.append("-")
    return "".join(out)


class Page:
    def __init__(self, root, rel):
        self.root = root
        self.rel = rel
        self.path = os.path.join(root, rel)
        with open(self.path, encoding="utf-8") as handle:
            self.text = handle.read()
        self.lines = self.text.split("\n")
        self.anchors = self._anchors()

    def _anchors(self):
        anchors = set()
        counts = {}
        in_code = False
        for line in self.lines:
            if line.startswith("```"):
                in_code = not in_code
                continue
            if in_code:
                continue
            match = HEADING.match(line)
            if match:
                slug = slugify(match.group(2))
                n = counts.get(slug, 0)
                counts[slug] = n + 1
                anchors.add(slug if n == 0 else f"{slug}-{n}")
        return anchors

    def is_normative(self):
        return not self.rel.startswith(PROVENANCE_ALLOWED) and self.rel not in ("provenance.md",)

    def header(self):
        fields = {}
        for line in self.lines[1:40]:
            match = re.match(r"^\|\s*([^|]+?)\s*\|\s*(.*?)\s*\|\s*$", line)
            if match and match.group(1) not in ("Field", "---"):
                fields[match.group(1)] = match.group(2)
            elif fields and not line.startswith("|"):
                break
        return fields


class Report:
    def __init__(self, quiet):
        self.errors = []
        self.warnings = []
        self.quiet = quiet

    def error(self, where, message):
        self.errors.append(f"ERROR {where}: {message}")

    def warn(self, where, message):
        self.warnings.append(f"WARN  {where}: {message}")

    def print(self):
        if not self.quiet:
            for line in self.warnings:
                print(line)
        for line in self.errors:
            print(line)
        print(f"check_docs: {len(self.errors)} errors, {len(self.warnings)} warnings")


def load_pages(docs):
    pages = {}
    for dirpath, _dirs, files in os.walk(docs):
        for name in files:
            if name.endswith(".md"):
                rel = os.path.relpath(os.path.join(dirpath, name), docs).replace(os.sep, "/")
                pages[rel] = Page(docs, rel)
    return pages


def strip_code(text):
    """Remove fenced code blocks, so that examples do not count as links or references."""
    return re.sub(r"```.*?```", "", text, flags=re.S)


def check_links(pages, docs, report):
    for rel, page in pages.items():
        body = strip_code(page.text)
        for match in LINK.finditer(body):
            target = match.group(1)
            if re.match(r"^[a-z]+://", target) or target.startswith("mailto:"):
                continue
            path, _, anchor = target.partition("#")
            if path == "":
                dest_rel = rel
            else:
                dest = os.path.normpath(os.path.join(os.path.dirname(page.path), path))
                if not os.path.exists(dest):
                    report.error(rel, f"broken link {target}")
                    continue
                if os.path.isdir(dest):
                    continue
                dest_rel = os.path.relpath(dest, docs).replace(os.sep, "/")
            if anchor:
                dest_page = pages.get(dest_rel)
                if dest_page is None:
                    continue
                if anchor not in dest_page.anchors:
                    report.error(rel, f"missing anchor #{anchor} in {dest_rel}")


def check_headers(pages, report):
    for rel, page in pages.items():
        if not page.lines or not page.lines[0].startswith("# "):
            report.error(rel, "the page does not start with an H1")
            continue
        h1s = [line for line in strip_code(page.text).split("\n") if line.startswith("# ")]
        if len(h1s) != 1:
            report.error(rel, f"{len(h1s)} H1 headings, expected 1")
        fields = page.header()
        for name in ("Status", "Scope", "Owner area"):
            if name not in fields:
                report.error(rel, f"header field {name} is missing")
        status = fields.get("Status", "")
        if STATUS_SENTENCE not in status.lower():
            report.error(rel, f"Status does not say '{STATUS_SENTENCE}'")
        if status.startswith("Normative") and "Depends on" not in fields:
            report.error(rel, "a normative page has no Depends on field")


def check_size(pages, report):
    for rel, page in pages.items():
        n = len(page.lines)
        if n > MAX_LINES:
            report.error(rel, f"{n} lines, above {MAX_LINES}")
        elif n > WARN_LINES:
            report.warn(rel, f"{n} lines, above {WARN_LINES}")


def check_language(pages, report):
    for rel, page in pages.items():
        for number, line in enumerate(page.lines, 1):
            for ch in line:
                if ch.isalpha() and ord(ch) > 0x024F and ch not in "µ":
                    name = unicodedata.name(ch, "UNKNOWN")
                    if not name.startswith(("GREEK", "LATIN")):
                        report.error(f"{rel}:{number}", f"non-English letter {ch!r} ({name})")
                        break


def check_machine_paths(pages, report):
    for rel, page in pages.items():
        for number, line in enumerate(page.lines, 1):
            if MACHINE_PATH.search(line):
                report.error(f"{rel}:{number}", "absolute machine path")


def check_provenance(pages, report):
    for rel, page in pages.items():
        if not page.is_normative():
            continue
        body = strip_code(page.text).split("\n")
        for number, line in enumerate(body, 1):
            for pattern, what in SANDBOX_LAB_PATTERNS:
                match = pattern.search(line)
                if match:
                    report.error(f"{rel}:{number}", f"{what} in a normative page: {match.group(0)!r}")


def table_rows(page):
    """Yield (line number, cells) for every body row of every table in a page."""
    lines = page.lines
    i = 0
    while i < len(lines):
        if lines[i].startswith("|") and i + 1 < len(lines) and re.match(r"^\|(\s*:?-+:?\s*\|)+\s*$", lines[i + 1]):
            header = [c.strip() for c in lines[i].strip().strip("|").split("|")]
            j = i + 2
            while j < len(lines) and lines[j].startswith("|"):
                cells = [c.strip() for c in re.split(r"(?<!\\)\|", lines[j].strip().strip("|"))]
                yield j + 1, header, cells
                j += 1
            i = j
        else:
            i += 1


def check_inventories(pages, docs, report):
    for rel, page in pages.items():
        if not rel.startswith("inventories/") or rel.endswith("README.md"):
            continue
        for number, header, cells in table_rows(page):
            if not header or header[-1].lower() != "anchor":
                continue
            last = cells[-1] if cells else ""
            match = LINK.search(last)
            if not match:
                report.error(f"{rel}:{number}", "inventory row with no anchor link")


def check_mandatory(pages, report):
    for rel in ("inventories/capabilities.md", "product/capabilities.md"):
        page = pages.get(rel)
        if page is None:
            report.error(rel, "the page is missing")
            continue
        for number, header, cells in table_rows(page):
            row = " | ".join(cells)
            lowered = [h.lower() for h in header]
            excluded = False
            for index, name in enumerate(lowered):
                if index < len(cells) and ("exclusion" in name or name.startswith("excluded")):
                    value = cells[index].strip().lower()
                    if value and value not in ("-", "—", "no", "none", "not excluded"):
                        excluded = True
                if index < len(cells) and name in ("final target",):
                    if cells[index].strip().lower().startswith(("no", "excluded")):
                        excluded = True
            if not excluded:
                continue
            capability = cells[0] if cells else ""
            for label, pattern in MANDATORY:
                if pattern.search(capability):
                    report.error(f"{rel}:{number}", f"the mandatory capability {label} is excluded")


def check_glossary(pages, report):
    page = pages.get("glossary.md")
    if page is None:
        report.error("glossary.md", "the glossary is missing")
        return
    seen = {}
    for number, header, cells in table_rows(page):
        if not header or header[0].lower() != "term":
            continue
        term = cells[0].strip().strip("`").lower()
        if term in seen:
            report.error(f"glossary.md:{number}", f"term {term!r} also defined on line {seen[term]}")
        seen[term] = number


def check_source(pages, source, report):
    if not source or not os.path.isdir(source):
        report.warn("--source", "sandbox-lab tree not readable; completeness checks not run")
        return
    def inventory(rel):
        page = pages.get(rel)
        return page.text if page else ""
    decisions = inventory("inventories/decisions.md")
    for name in sorted(os.listdir(os.path.join(source, "docs", "decisions"))):
        match = re.match(r"((?:CP-)?DR-\d+)-", name)
        if match and not re.search(r"\|\s*" + re.escape(match.group(1)) + r"\s*\|", decisions):
            report.error("inventories/decisions.md", f"record {match.group(1)} has no row")
    patches = inventory("inventories/patches.md")
    root = os.path.join(source, "third_party", "patches")
    for dirpath, _dirs, files in os.walk(root):
        if "/wip" in dirpath.replace(os.sep, "/"):
            continue
        for name in files:
            if name.endswith(".patch"):
                rel = os.path.relpath(os.path.join(dirpath, name), root).replace(os.sep, "/")
                if rel not in patches:
                    report.error("inventories/patches.md", f"patch {rel} has no row")
    invariants = inventory("inventories/invariants.md")
    with open(os.path.join(source, "docs", "architecture", "invariants.md"), encoding="utf-8") as handle:
        for match in re.finditer(r"^\|\s*([A-Z]{1,2}-\d+)\s*\|", handle.read(), re.M):
            if not re.search(r"\|\s*" + re.escape(match.group(1)) + r"\s*\|", invariants):
                report.error("inventories/invariants.md", f"invariant {match.group(1)} has no row")
    capabilities = inventory("inventories/capabilities.md")
    for group in ("common", "vmm", "runtime", "control-plane", "data-plane", "guest", "tools"):
        base = os.path.join(source, "crates", group)
        if not os.path.isdir(base):
            continue
        for name in sorted(os.listdir(base)):
            cargo = os.path.join(base, name, "Cargo.toml")
            if os.path.exists(cargo):
                path = f"crates/{group}/{name}"
                if f"`{path}`" not in capabilities:
                    report.error("inventories/capabilities.md", f"package {path} has no row")
    if os.path.exists(os.path.join(source, "sdks", "rust", "Cargo.toml")) and "`sdks/rust`" not in capabilities:
        report.error("inventories/capabilities.md", "package sdks/rust has no row")



FORBIDDEN_IN_SCHEMAS = re.compile(r"sandbox-lab|sandboxlet|\b(?:CP-)?DR-\d+\b|crates/|specs/")


def check_gateway_tables(docs, report):
    """The desktop gateway's page names every close code with its reason and every refusal that the
    code beside these pages has."""
    root = os.path.dirname(docs)
    close = os.path.join(root, "crates/common/desktop-protocol/src/close.rs")
    refusal = os.path.join(root, "crates/data-plane/desktop-gateway/src/refusal.rs")
    if not (os.path.exists(close) and os.path.exists(refusal)):
        return
    page = os.path.join(docs, "control-plane/desktop-gateway.md")
    with open(page) as f, open(close) as c, open(refusal) as r:
        text, close, refusal = f.read(), c.read(), r.read()
    codes = dict(re.findall(r"GatewayClose::(\w+) => (\d+)", close))
    words = dict(re.findall(r'GatewayClose::(\w+) => "([^"]+)"', close))
    reconnects = close.split("fn reconnectable")[1].split("\n    }\n")[0]
    for name, code in codes.items():
        rows = [row for row in text.splitlines() if row.startswith(f"| {code} | `{words[name]}` |")]
        says = "Yes" if re.search(rf"GatewayClose::{name}\b", reconnects) else "No"
        if len(rows) != 1 or not rows[0].endswith(f"| {says} |"):
            report.error("control-plane/desktop-gateway.md", f"no row of the close code {code} `{words[name]}`, reconnect {says}")
    for reason in re.findall(r'Refusal::\w+ => "(\w+)"', refusal):
        if not any(row.startswith("| `") and f"`{reason}`" in row.split("|")[1] for row in text.splitlines()):
            report.error("control-plane/desktop-gateway.md", f"no row of the refusal `{reason}`")


def check_schemas(docs, report):
    """The executable contracts: JSON Schemas parse and every $ref resolves; protobuf files have unique message names,
    unique field numbers within a message and imports that exist; no file names the source's records or paths."""
    base = os.path.join(docs, "contracts", "schemas")
    if not os.path.isdir(base):
        return
    for name in sorted(os.listdir(base)):
        path = os.path.join(base, name)
        where = f"contracts/schemas/{name}"
        text = open(path, encoding="utf-8").read()
        if FORBIDDEN_IN_SCHEMAS.search(text):
            report.error(where, f"names the source: {FORBIDDEN_IN_SCHEMAS.search(text).group(0)!r}")
        if name.endswith(".json"):
            try:
                doc = json.loads(text)
            except json.JSONDecodeError as e:
                report.error(where, f"not JSON: {e}")
                continue
            defs = doc.get("$defs", {})
            for target in sorted(set(re.findall(r'"#/\$defs/([A-Za-z0-9_]+)"', text))):
                if target not in defs:
                    report.error(where, f"unresolved $ref {target}")
        elif name.endswith(".proto"):
            for imp in re.findall(r'^import "([^"]+)";', text, re.M):
                if not os.path.exists(os.path.join(base, imp)):
                    report.error(where, f"imports a missing file {imp}")
            names = re.findall(r"^(?:message|enum) (\w+)", text, re.M)
            for dup in sorted({n for n in names if names.count(n) > 1}):
                report.error(where, f"two definitions named {dup}")
            body = re.sub(r"//[^\n]*", "", text)
            for m in re.finditer(r"^message (\w+) \{", body, re.M):
                depth, i = 1, m.end()
                while depth and i < len(body):
                    depth += {"{": 1, "}": -1}.get(body[i], 0)
                    i += 1
                inner = body[m.end():i - 1]
                inner = re.sub(r"\b(?:message|enum) \w+ \{[^{}]*\}", "", inner)
                numbers = [int(n) for n in re.findall(r"=\s*(\d+)\s*[;\[]", inner)]
                for dup in sorted({n for n in numbers if numbers.count(n) > 1}):
                    report.error(where, f"message {m.group(1)} uses field number {dup} twice")

def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    here = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    parser.add_argument("--docs", default=here)
    parser.add_argument("--source", default=None)
    parser.add_argument("--quiet", action="store_true", help="print errors only")
    args = parser.parse_args()
    report = Report(args.quiet)
    pages = load_pages(args.docs)
    check_links(pages, args.docs, report)
    check_headers(pages, report)
    check_size(pages, report)
    check_language(pages, report)
    check_machine_paths(pages, report)
    check_provenance(pages, report)
    check_inventories(pages, args.docs, report)
    check_mandatory(pages, report)
    check_glossary(pages, report)
    check_schemas(args.docs, report)
    check_gateway_tables(args.docs, report)
    if args.source:
        check_source(pages, args.source, report)
    report.print()
    return 1 if report.errors else 0


if __name__ == "__main__":
    sys.exit(main())
