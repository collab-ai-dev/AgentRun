#!/usr/bin/env python3
"""Measures, inside a guest and as root, what reading a toolkit costs; prints one JSON object.

    toolkit-guest-measure.py [--toolkit /opt/skill] [--export /mnt/exports] [--copy DIR]
                             [--tree /run/agentrun-storage/toolkits] [--repeat 5]

`loads`: every file of a tree read whole and timed: the toolkit mount and the export, first and
again; a copy of the toolkit on the root disk after dropping the caches, and again; both trees
after dropping the caches. Each load names the NFS calls it made, from /proc/self/mountstats,
each filesystem's statistics counted once (a bind mount shows the statistics of the filesystem it
binds, so summing by mount point would count them twice).

`nfs`: per mount point, each operation's count, mean RTT and mean execute time.

`mounts`: the time of mount(2) of the toolkit tree with the agent's own options plus
`nosharecache` (so each mount is a filesystem of its own, not the agent's mount again), of a bind
over it, and of an overlay over it, --repeat times each; medians reported.
"""

import argparse
import ctypes
import ctypes.util
import json
import os
import shutil
import statistics
import sys
import tempfile
import time

MS_RDONLY = 1
MS_BIND = 4096
MNT_DETACH = 2

# The agent's options of the tree of toolkit mounts, after the server's address and ports.
TREE_CACHE = "acregmin=3600,acregmax=3600,acdirmin=3600,acdirmax=3600,lookupcache=all"
TREE_TAIL = "nocto,noacl,hard,nolock,rsize=1048576"
OVERLAY_OPTIONS = "index=off,metacopy=off,redirect_dir=nofollow,xino=off"

LIBC = ctypes.CDLL(ctypes.util.find_library("c") or "libc.so.6", use_errno=True)
LIBC.mount.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_ulong, ctypes.c_char_p]
LIBC.umount2.argtypes = [ctypes.c_char_p, ctypes.c_int]


def die(message):
    print(f"toolkit-guest-measure: {message}", file=sys.stderr)
    sys.exit(1)


def mount(source, target, fstype, flags, data):
    result = LIBC.mount(
        source.encode() if source else None,
        target.encode(),
        fstype.encode() if fstype else None,
        flags,
        data.encode() if data else None,
    )
    if result != 0:
        error = ctypes.get_errno()
        raise OSError(error, f"mount {source} on {target}: {os.strerror(error)}")


def umount(target):
    if LIBC.umount2(target.encode(), MNT_DETACH) != 0:
        error = ctypes.get_errno()
        raise OSError(error, f"umount {target}: {os.strerror(error)}")


def drop_caches():
    os.sync()
    with open("/proc/sys/vm/drop_caches", "w") as handle:
        handle.write("3\n")


def mountstats():
    """Per NFS mount point: its filesystem's identity and its per-operation statistics."""
    mounts = {}
    current = None
    try:
        with open("/proc/self/mountstats") as handle:
            lines = handle.read().splitlines()
    except OSError:
        return mounts
    in_ops = False
    for line in lines:
        if line.startswith("device "):
            words = line.split()
            current = None
            in_ops = False
            if "fstype" in words and words[words.index("fstype") + 1].startswith("nfs"):
                point = words[words.index("on") + 1]
                current = {"device": words[1], "point": point, "identity": [words[1]], "ops": {}}
                mounts[point] = current
            continue
        if current is None:
            continue
        stripped = line.strip()
        if stripped.startswith(("age:", "events:", "bytes:", "xprt:")):
            current["identity"].append(stripped)
        elif stripped == "per-op statistics":
            in_ops = True
        elif in_ops and ":" in stripped:
            name, _, rest = stripped.partition(":")
            values = rest.split()
            if len(values) >= 8 and values[0].isdigit():
                current["ops"][name] = [int(v) for v in values[:8]]
    for stats in mounts.values():
        stats["identity"] = "\n".join(stats["identity"])
    return mounts


def filesystems(stats):
    """Each filesystem once: a bind mount repeats its filesystem's statistics exactly."""
    seen = {}
    for point in sorted(stats):
        seen.setdefault(stats[point]["identity"], stats[point])
    return list(seen.values())


def calls(before, after):
    """The NFS calls made between two readings, each filesystem counted once."""
    totals = {}
    earlier = {fs["identity"]: fs for fs in filesystems(before)}
    for fs in filesystems(after):
        old = earlier.get(fs["identity"])
        # A filesystem's identity holds its counters, so it changes as it is used: match it by
        # device and point instead, then subtract.
        if old is None:
            old = next(
                (b for b in before.values() if b["device"] == fs["device"] and b["point"] == fs["point"]),
                None,
            )
        for op, values in fs["ops"].items():
            delta = values[0] - (old["ops"].get(op, [0])[0] if old else 0)
            if delta > 0:
                totals[op] = totals.get(op, 0) + delta
    return totals


def load(name, path):
    """Reads every file of `path` whole; answers what it cost."""
    before = mountstats()
    files = 0
    total = 0
    started = time.monotonic()
    for root, _dirs, names in os.walk(path):
        for entry in names:
            full = os.path.join(root, entry)
            if os.path.islink(full) or not os.path.isfile(full):
                continue
            with open(full, "rb", buffering=0) as handle:
                while True:
                    chunk = handle.read(1 << 20)
                    if not chunk:
                        break
                    total += len(chunk)
            files += 1
    secs = time.monotonic() - started
    return {
        "name": name,
        "path": path,
        "files": files,
        "bytes": total,
        "secs": round(secs, 6),
        "nfs_calls": calls(before, mountstats()),
    }


def nfs_summary():
    summary = {}
    for point, stats in sorted(mountstats().items()):
        ops = {}
        for op, values in stats["ops"].items():
            count = values[0]
            if count == 0:
                continue
            ops[op] = {
                "count": count,
                "mean_rtt_ms": round(values[6] / count, 3),
                "mean_execute_ms": round(values[7] / count, 3),
            }
        summary[point] = ops
    return summary


def tree_mount(tree):
    """The source and the server's address and ports of the agent's mount of the tree."""
    with open("/proc/self/mountinfo") as handle:
        for line in handle:
            left, _, right = line.partition(" - ")
            fields = left.split()
            if len(fields) < 5 or fields[4] != tree:
                continue
            fstype, source, options = (right.split() + ["", "", ""])[:3]
            if not fstype.startswith("nfs"):
                continue
            kept = {}
            for option in options.split(","):
                key, _, value = option.partition("=")
                if key in ("addr", "proto", "port", "mountaddr", "mountvers", "mountproto", "mountport"):
                    kept[key] = value
            return source, kept
    die(f"{tree} is not an NFS mount")
    return None, None


def agent_options(server):
    addr = server.get("addr", "")
    proto = server.get("proto", "tcp")
    port = server.get("port", "2049")
    head = (
        f"vers=3,addr={addr},proto={proto},port={port},mountaddr={server.get('mountaddr', addr)},"
        f"mountvers=3,mountproto={server.get('mountproto', proto)},mountport={server.get('mountport', port)}"
    )
    return f"{head},{TREE_CACHE},{TREE_TAIL},nosharecache"


def timed(action):
    started = time.monotonic()
    action()
    return (time.monotonic() - started) * 1000.0


def mount_times(tree, repeat, scratch):
    source, server = tree_mount(tree)
    options = agent_options(server)
    point = os.path.join(scratch, "nfs")
    bind = os.path.join(scratch, "bind")
    merged = os.path.join(scratch, "overlay")
    upper = os.path.join(scratch, "upper")
    work = os.path.join(scratch, "work")
    for directory in (point, bind, merged, upper, work):
        os.makedirs(directory, exist_ok=True)
    nfs_ms, bind_ms, overlay_ms = [], [], []
    for _ in range(repeat):
        nfs_ms.append(timed(lambda: mount(source, point, "nfs", MS_RDONLY, options)))
        bind_ms.append(timed(lambda: mount(point, bind, None, MS_BIND, None)))
        overlay_data = f"lowerdir={point},upperdir={upper},workdir={work},{OVERLAY_OPTIONS}"
        overlay_ms.append(timed(lambda: mount("overlay", merged, "overlay", 0, overlay_data)))
        for target in (merged, bind, point):
            umount(target)
        shutil.rmtree(upper)
        shutil.rmtree(work)
        os.makedirs(upper)
        os.makedirs(work)
    return {
        "source": source,
        "options": options,
        "repeat": repeat,
        "nfs_ms": round(statistics.median(nfs_ms), 3),
        "bind_ms": round(statistics.median(bind_ms), 3),
        "overlay_ms": round(statistics.median(overlay_ms), 3),
        "samples": {"nfs_ms": nfs_ms, "bind_ms": bind_ms, "overlay_ms": overlay_ms},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--toolkit", default="/opt/skill", help="the toolkit mount")
    parser.add_argument("--export", default="/mnt/exports", help="the tree of exports")
    parser.add_argument("--copy", default="/root/toolkit-measure-copy", help="the copy on the root disk")
    parser.add_argument("--tree", default="/run/agentrun-storage/toolkits", help="the agent's toolkit tree")
    parser.add_argument("--repeat", type=int, default=5)
    args = parser.parse_args()
    if os.geteuid() != 0:
        die("runs as root: it drops caches and mounts")
    for path in (args.toolkit, args.export):
        if not os.path.isdir(path):
            die(f"{path} is not a directory")

    loads = [
        load("toolkit-first", args.toolkit),
        load("toolkit-again", args.toolkit),
        load("export-first", args.export),
        load("export-again", args.export),
    ]
    if os.path.exists(args.copy):
        shutil.rmtree(args.copy)
    shutil.copytree(args.toolkit, args.copy, symlinks=True)
    drop_caches()
    loads.append(load("root-copy-after-drop", args.copy))
    loads.append(load("root-copy-again", args.copy))
    drop_caches()
    loads.append(load("toolkit-after-drop", args.toolkit))
    loads.append(load("export-after-drop", args.export))
    shutil.rmtree(args.copy)

    nfs = nfs_summary()
    # The overlay's upper goes where the agent puts a writable toolkit's: on the root's disk.
    base = "/run/agentrun-storage/root" if os.path.isdir("/run/agentrun-storage/root") else "/run"
    scratch = tempfile.mkdtemp(prefix="toolkit-measure-", dir=base)
    try:
        mounts = mount_times(args.tree, args.repeat, scratch)
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
    print(json.dumps({"loads": loads, "nfs": nfs, "mounts": mounts}, sort_keys=True))


if __name__ == "__main__":
    main()
