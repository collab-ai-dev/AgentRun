#!/usr/bin/env python3
"""Turn the Bazel BUILD files of gVisor's test/util and test/syscalls/linux into Makefile.gen.

Usage (from the work directory, which holds test/util, test/syscalls/linux and shim/):
    python3 generate_makefile.py

Each cc_binary of //test/syscalls/linux becomes a static binary bin/<name> linked from the source
closure over its dependencies within the two packages, its sources and the shims sorted. Every
source, .c and .S included, compiles with $(CXX) $(CXXFLAGS). Dependencies outside the packages (absl,
gtest, gmock, libcap and the rest) come from the build image's distribution packages. Sources whose
names hold arm64 or aarch64 are dropped. The runfiles source of the test utilities is replaced by
shim/runfiles_stub.cc and Google Benchmark by shim/benchmark_stub.cc. A binary one of whose own
sources has a line that starts `int main(` links without the test utilities' main: a static link
of both mains is a duplicate symbol.

Prints `binaries N objects M`. Standard library only.
"""

import os
import re
import sys

PACKAGES = ("test/util", "test/syscalls/linux")
KINDS = ("cc_binary", "cc_library", "cc_test", "cc_proto_library")
RULE = re.compile(r"^(%s)\(\n(.*?)^\)" % "|".join(KINDS), re.M | re.S)
FIELD = re.compile(r"^    ([a-z_]+) = ", re.M)
QUOTED = re.compile(r'"([^"]*)"')
SOURCE = re.compile(r"\.(cc|c|S)$")
RUNFILES = "test/util/test_util_runfiles.cc"
TEST_MAIN = "test/util/test_main.cc"
SHIMS = ("shim/runfiles_stub.cc", "shim/benchmark_stub.cc")
OWN_MAIN = re.compile(r"^int main\(", re.M)

CXXFLAGS = ("-std=c++17 -O1 -g0 -w -fpermissive -I. -Ishim -D_GNU_SOURCE -U_FORTIFY_SOURCE -D_FORTIFY_SOURCE=0 "
            "-DGTEST_HAS_PTHREAD=1 -pthread")
LIBS = ("-Wl,--start-group $(wildcard /usr/lib/x86_64-linux-gnu/libabsl_*.a) -Wl,--end-group "
        "-lgmock -lgtest -lcap -lpthread -lrt")


def fields(body):
    """{field: text} of a rule's body; a field runs until the next 4-space-indented `field =`."""
    starts = list(FIELD.finditer(body))
    out = {}
    for i, m in enumerate(starts):
        end = starts[i + 1].start() if i + 1 < len(starts) else len(body)
        out[m.group(1)] = body[m.end():end]
    return out


def label(pkg, text):
    if text.startswith(":"):
        return f"//{pkg}{text}"
    if text.startswith("//") and ":" not in text:
        return f"{text}:{text.rsplit('/', 1)[-1]}"
    return text


def path_of(pkg, src):
    if src.startswith("//"):
        where, _, name = src[2:].partition(":")
        return f"{where}/{name}"
    if src.startswith(":"):
        return f"{pkg}/{src[1:]}"
    return f"{pkg}/{src}"


def rules():
    """{//pkg:name: (kind, sources, deps)} of the two packages."""
    table = {}
    for pkg in PACKAGES:
        with open(os.path.join(pkg, "BUILD"), encoding="utf-8") as f:
            text = f.read()
        for m in RULE.finditer(text):
            kind, f = m.group(1), fields(m.group(2))
            names = QUOTED.findall(f.get("name", ""))
            if not names:
                continue
            srcs = [path_of(pkg, s) for s in QUOTED.findall(f.get("srcs", ""))
                    if SOURCE.search(s) and "arm64" not in s and "aarch64" not in s]
            deps = [label(pkg, d) for d in QUOTED.findall(f.get("deps", ""))]
            table[f"//{pkg}:{names[0]}"] = (kind, srcs, deps)
    return table


def closure(table):
    memo = {}

    def sources(name, seen):
        if name in memo:
            return memo[name]
        if name in seen or name not in table:
            return []
        seen = seen | {name}
        out = list(table[name][1])
        for dep in table[name][2]:
            for s in sources(dep, seen):
                if s not in out:
                    out.append(s)
        memo[name] = out
        return out

    return lambda name: sources(name, frozenset())


def own_main(srcs):
    for src in srcs:
        try:
            with open(src, encoding="utf-8", errors="replace") as f:
                if OWN_MAIN.search(f.read()):
                    return True
        except OSError:
            continue
    return False


def obj(src):
    return f"obj/{src}.o"


def main(argv):
    if argv:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    table = rules()
    of = closure(table)
    binaries = {}
    for name, (kind, srcs, _) in sorted(table.items()):
        if kind != "cc_binary" or not name.startswith("//test/syscalls/linux:"):
            continue
        sources = [s for s in of(name) if s != RUNFILES]
        if own_main(srcs):
            sources = [s for s in sources if s != TEST_MAIN]
        # Sorted, so the objects' order on the link line does not follow the dependency walk.
        binaries[name.split(":", 1)[1]] = sorted(set(sources) | set(SHIMS))
    objects = sorted({s for sources in binaries.values() for s in sources})
    lines = [
        "# Written by generate_makefile.py from the BUILD files of test/util and test/syscalls/linux.",
        f"CXXFLAGS := {CXXFLAGS}",
        f"LIBS := {LIBS}",
        "",
        "all: " + " ".join(f"bin/{b}" for b in sorted(binaries)),
        ".PHONY: all",
        "",
    ]
    for src in objects:
        lines += [f"{obj(src)}: {src}", "\t@mkdir -p $(dir $@)", "\t$(CXX) $(CXXFLAGS) -c $< -o $@", ""]
    for b, sources in sorted(binaries.items()):
        lines += [f"bin/{b}: " + " ".join(obj(s) for s in sources), "\t@mkdir -p bin",
                  "\t$(CXX) -static -pthread -o $@ $^ $(LIBS)", ""]
    with open("Makefile.gen", "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    print(f"binaries {len(binaries)} objects {len(objects)}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
