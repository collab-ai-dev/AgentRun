#!/usr/bin/env python3
"""A static Makefile (Makefile.gen) for gVisor's test/perf/linux programs, from its Bazel BUILD files.

Run in a directory that holds gVisor's test/util and test/perf/linux and shim/runfiles_stub.cc.
Each cc_binary of test/perf/linux links the sorted set of the sources it reaches through the
cc_library rules of the two packages (labels `:name` and `//package:name`), less
test/util/test_util_runfiles.cc, then the stub. Every source, `.c` and `.S` included, is compiled by
$(CXX) with one set of flags; the absl archives are make's wildcard at build time, so the object
order and the compiler stay those that the programs' digest was taken of. Prints
`binaries N objects M`.
"""

import os
import re

PACKAGES = ("test/util", "test/perf/linux")
STUB = "shim/runfiles_stub.cc"
DROPPED = "test/util/test_util_runfiles.cc"


def rules(package):
    """{label: (kind, [sources], [deps])} of the cc_binary and cc_library rules of one BUILD file."""
    text = open(os.path.join(package, "BUILD")).read()
    out = {}
    for m in re.finditer(r"(?ms)^(cc_binary|cc_library)\((.*?)^\)", text):
        kind, body = m.group(1), m.group(2)
        name = re.search(r'\bname\s*=\s*"([^"]+)"', body)
        if not name:
            continue

        def strings(field):
            f = re.search(r"\b%s\s*=\s*(.*?)(?:\n\s*[a-z_]+\s*=|\Z)" % field, body, re.S)
            return re.findall(r'"([^"]+)"', f.group(1)) if f else []

        srcs = [os.path.join(package, s) for s in strings("srcs")
                if s.endswith((".cc", ".c", ".S")) and "arm64" not in s and "aarch64" not in s]
        deps = []
        for d in strings("deps"):
            if d.startswith(":"):
                deps.append("//%s%s" % (package, d))
            elif d.startswith("//") and d[2:].split(":")[0] in PACKAGES:
                deps.append(d)
        out["//%s:%s" % (package, name.group(1))] = (kind, srcs, deps)
    return out


def main():
    every = {}
    for package in PACKAGES:
        every.update(rules(package))
    binaries = {}
    for label, (kind, srcs, deps) in every.items():
        if kind != "cc_binary" or not label.startswith("//test/perf/linux:"):
            continue
        seen, stack, sources = set(), [label], set()
        while stack:
            current = stack.pop()
            if current in seen or current not in every:
                continue
            seen.add(current)
            _, s, d = every[current]
            sources.update(s)
            stack += d
        binaries[label.split(":")[1]] = sorted(sources - {DROPPED}) + [STUB]
    objects = sorted({s for srcs in binaries.values() for s in srcs})
    lines = [
        "CXXFLAGS := -std=c++17 -O2 -g0 -w -fpermissive -I. -I/opt/benchmark/include -D_GNU_SOURCE -DGTEST_HAS_PTHREAD=1 -pthread",
        "LIBS := /opt/benchmark/lib/libbenchmark.a -Wl,--start-group $(wildcard /usr/lib/x86_64-linux-gnu/libabsl_*.a) "
        "-Wl,--end-group -lgmock -lgtest -lcap -lpthread -lrt",
        "",
        "all: %s" % " ".join("bin/%s" % b for b in sorted(binaries)),
        "",
    ]
    for src in objects:
        lines += ["obj/%s.o: %s" % (src, src), "\t@mkdir -p $(dir $@)", "\t$(CXX) $(CXXFLAGS) -c $< -o $@", ""]
    for name, srcs in sorted(binaries.items()):
        lines += ["bin/%s: %s" % (name, " ".join("obj/%s.o" % s for s in srcs)), "\t@mkdir -p bin",
                  "\t$(CXX) -static -o $@ $^ $(LIBS)", ""]
    with open("Makefile.gen", "w") as handle:
        handle.write("\n".join(lines))
    print("binaries %d objects %d" % (len(binaries), len(objects)))


if __name__ == "__main__":
    main()
