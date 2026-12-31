#!/usr/bin/env python3
"""Writes one image per business into a new OCI layout beside the All-in-One image.

    scripts/aio-business-images.py --layout LAYOUT --out LAYOUT [--count N] [--data-mib N]
                                   [--env NAME=VALUE]... [--files DIR] [--description FILE]

(--source is taken for --layout.)

Offline and deterministic: the same source and options give the same bytes. The new layout holds
the AIO image's blobs (hard-linked, copied where the two layouts are on different filesystems)
and, for each business i from 0 to N-1, one more gzip layer over the AIO image holding:

  /opt/biz/data.bin                  --data-mib MiB from random.Random(i), so no two businesses
                                     share their data
  /opt/biz/id                        i
  /opt/biz/server.py                 holds the data resident, as an application holds its code,
                                     then answers i to GET on the port its command line names
  /opt/gem/supervisord/biz.conf      [program:biz], started and restarted by the image's own
                                     supervisord, which includes that directory, on loopback
                                     port 9900

Each layer is a PAX tar: every entry has mtime 0, uid/gid 0 and the owner names root, every file
mode 0644 and the directory 0755; its gzip stream has mtime 0 at gzip's default level. The business's config
gains BIZ_ID=<i> and DISABLE_BROWSER=true (the image's own switch that starts neither the browser
nor the MCP server that drives it), and then each --env, a later value of a name in place of an
earlier one. Business i also gets every layer <i>-*.tar.gz of the --files directory, in the
order of their names, over its own. The layout names the AIO image `aio` and business i `biz-<i>`.

A source whose last layer is not gzip is refused. The description (the --description file, and
stdout) lists every image of the new layout with its digests.
"""

import argparse
import copy
import errno
import gzip
import hashlib
import io
import json
import os
import random
import shutil
import sys
import tarfile

INDEX_MEDIA = "application/vnd.oci.image.index.v1+json"
MANIFEST_MEDIA = "application/vnd.oci.image.manifest.v1+json"
DOCKER_LIST_MEDIA = "application/vnd.docker.distribution.manifest.list.v2+json"
DOCKER_MANIFEST_MEDIA = "application/vnd.docker.distribution.manifest.v2+json"
GZIP_LAYER_MEDIA = "application/vnd.oci.image.layer.v1.tar+gzip"
REF_NAME = "org.opencontainers.image.ref.name"
SUBJECT = "io.containerd.manifest.subject"
BUSINESS_PORT = 9900

SERVER = '''import http.server
import sys

PORT = int(sys.argv[1])
with open("/opt/biz/id") as handle:
    ID = handle.read().strip().encode()
# The business's data, held as an application holds its code.
with open("/opt/biz/data.bin", "rb") as handle:
    DATA = handle.read()


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Length", str(len(ID)))
        self.end_headers()
        self.wfile.write(ID)

    def log_message(self, *args):
        pass


http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
'''

PROGRAM = """[program:biz]
command=/usr/bin/env python3 /opt/biz/server.py {port}
directory=/opt/biz
autostart=true
autorestart=true
priority=950
redirect_stderr=true
stdout_logfile=/dev/null
"""


def die(message):
    print(f"aio-business-images: {message}", file=sys.stderr)
    sys.exit(1)


def blob_path(layout, digest):
    algorithm, _, hexdigest = digest.partition(":")
    return os.path.join(layout, "blobs", algorithm, hexdigest)


def read_json(path):
    with open(path, "rb") as handle:
        return json.load(handle)


def read_blob(layout, digest):
    with open(blob_path(layout, digest), "rb") as handle:
        data = handle.read()
    if "sha256:" + hashlib.sha256(data).hexdigest() != digest:
        die(f"blob {digest} of {layout} does not match its digest")
    return data


def write_blob(layout, data):
    digest = "sha256:" + hashlib.sha256(data).hexdigest()
    path = blob_path(layout, digest)
    if not os.path.exists(path):
        with open(path + ".partial", "wb") as handle:
            handle.write(data)
        os.rename(path + ".partial", path)
    return digest, len(data)


def host_arch():
    machine = os.uname().machine.lower()
    return {"x86_64": "amd64", "aarch64": "arm64"}.get(machine, machine)


def the_image(layout):
    """The one image of a layout: its manifest descriptor, an index's entry for this host."""
    index = read_json(os.path.join(layout, "index.json"))
    entries = [
        entry
        for entry in index.get("manifests", [])
        if SUBJECT not in (entry.get("annotations") or {})
    ]
    if len(entries) != 1:
        die(f"{layout} holds {len(entries)} images, not one")
    entry = entries[0]
    while entry.get("mediaType") in (INDEX_MEDIA, DOCKER_LIST_MEDIA):
        nested = json.loads(read_blob(layout, entry["digest"]))
        candidates = [
            m
            for m in nested.get("manifests", [])
            if (m.get("platform") or {}).get("architecture") == host_arch()
            and (m.get("platform") or {}).get("os", "linux") == "linux"
            and SUBJECT not in (m.get("annotations") or {})
        ]
        if len(candidates) != 1:
            die(f"{layout}'s index names {len(candidates)} images for linux/{host_arch()}")
        entry = candidates[0]
    return entry


def link_or_copy(source, target):
    try:
        os.link(source, target)
    except OSError as error:
        if error.errno not in (errno.EXDEV, errno.EPERM, errno.EMLINK):
            raise
        shutil.copyfile(source, target)


def link_blobs(source, out):
    for algorithm in sorted(os.listdir(os.path.join(source, "blobs"))):
        directory = os.path.join(source, "blobs", algorithm)
        os.makedirs(os.path.join(out, "blobs", algorithm), exist_ok=True)
        for name in sorted(os.listdir(directory)):
            target = os.path.join(out, "blobs", algorithm, name)
            if not os.path.exists(target):
                link_or_copy(os.path.join(directory, name), target)


def entry(name, size=0, mode=0o644, directory=False):
    info = tarfile.TarInfo(name)
    info.mtime = 0
    info.uid = info.gid = 0
    info.uname = info.gname = "root"
    if directory:
        info.type = tarfile.DIRTYPE
        info.mode = 0o755
    else:
        info.size = size
        info.mode = mode
    return info


def business_layer(out, i, data_mib):
    """Writes business i's gzip layer as a blob of `out`; answers (digest, size, diff_id).

    Built whole in memory and compressed by gzip.compress, so its bytes are what any builder of
    the same layer with the same Python writes."""
    data = random.Random(i).randbytes(data_mib * 1024 * 1024)
    files = [
        ("opt/biz/data.bin", data, 0o644),
        ("opt/biz/id", f"{i}\n".encode(), 0o644),
        ("opt/biz/server.py", SERVER.encode(), 0o644),
        ("opt/gem/supervisord/biz.conf", PROGRAM.format(port=BUSINESS_PORT).encode(), 0o644),
    ]
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w", format=tarfile.PAX_FORMAT) as tar:
        tar.addfile(entry("opt/biz", directory=True))
        for name, content, mode in files:
            tar.addfile(entry(name, size=len(content), mode=mode), io.BytesIO(content))
    uncompressed = raw.getvalue()
    compressed = gzip.compress(uncompressed, mtime=0)
    digest, size = write_blob(out, compressed)
    return digest, size, "sha256:" + hashlib.sha256(uncompressed).hexdigest()


def with_env(env, name, value):
    kept = [item for item in env if not item.startswith(name + "=")]
    return kept + [f"{name}={value}"]


def environment(text):
    name, equals, value = text.partition("=")
    if not name or not equals:
        raise argparse.ArgumentTypeError(f"{text!r} is not NAME=VALUE")
    if name == "BIZ_ID":
        raise argparse.ArgumentTypeError("BIZ_ID is each business's own")
    return name, value


def layers_of_files(directory, count):
    """The further layers of each business: {i: [path...]}. A file of no business is refused, for
    it would be missed in no image."""
    layers = {i: [] for i in range(count)}
    for name in sorted(os.listdir(directory)):
        number, dash, rest = name.partition("-")
        if not dash or not rest.endswith(".tar.gz") or not number.isdecimal() or int(number) >= count:
            die(f"{directory}/{name} is not <i>-<name>.tar.gz of a business i below {count}")
        layers[int(number)].append(os.path.join(directory, name))
    return layers


def add_layer(out, path):
    """Writes a gzip tar as a blob of `out`; answers (digest, size, diff_id)."""
    with open(path, "rb") as handle:
        compressed = handle.read()
    try:
        uncompressed = gzip.decompress(compressed)
    except (OSError, EOFError) as error:
        die(f"{path} is no gzip stream: {error}")
    digest, size = write_blob(out, compressed)
    return digest, size, "sha256:" + hashlib.sha256(uncompressed).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--layout", "--source", dest="source", required=True, help="the AIO image's OCI layout")
    parser.add_argument("--out", required=True, help="a new directory for the business layout")
    parser.add_argument("--count", type=int, default=20, help="businesses (default 20)")
    parser.add_argument("--data-mib", type=int, default=50, help="MiB of data each (default 50)")
    parser.add_argument("--env", action="append", default=[], type=environment, metavar="NAME=VALUE",
                        help="a variable of every business's environment; repeated")
    parser.add_argument("--files", metavar="DIR", help="further layers, <i>-*.tar.gz for business i")
    parser.add_argument("--description", help="also write the description here")
    args = parser.parse_args()
    if args.count < 1 or args.data_mib < 1:
        die("--count and --data-mib are at least 1")
    if os.path.exists(args.out) and os.listdir(args.out):
        die(f"{args.out} exists and is not empty")
    further = layers_of_files(args.files, args.count) if args.files else {}

    source_entry = the_image(args.source)
    manifest_bytes = read_blob(args.source, source_entry["digest"])
    manifest = json.loads(manifest_bytes)
    layers = manifest.get("layers") or []
    if not layers:
        die("the source image has no layers")
    last_media = layers[-1].get("mediaType", "")
    if not last_media.endswith("gzip"):
        die(f"the source's last layer is {last_media or 'untyped'}, not gzip")
    config_bytes = read_blob(args.source, manifest["config"]["digest"])
    config = json.loads(config_bytes)

    os.makedirs(os.path.join(args.out, "blobs", "sha256"), exist_ok=True)
    link_blobs(args.source, args.out)
    with open(os.path.join(args.out, "oci-layout"), "w") as handle:
        json.dump({"imageLayoutVersion": "1.0.0"}, handle)

    manifest_media = manifest.get("mediaType") or source_entry.get("mediaType") or MANIFEST_MEDIA
    aio_entry = {
        "mediaType": manifest_media,
        "digest": source_entry["digest"],
        "size": source_entry["size"],
        "annotations": {REF_NAME: "aio"},
    }
    if source_entry.get("platform"):
        aio_entry["platform"] = source_entry["platform"]
    index_entries = [aio_entry]
    described = []
    for i in range(args.count):
        layer_digest, layer_size, diff_id = business_layer(args.out, i, args.data_mib)
        added = [(layer_digest, layer_size, diff_id)]
        added += [add_layer(args.out, path) for path in further.get(i, [])]
        business_config = copy.deepcopy(config)
        exec_config = business_config.setdefault("config", {}) or {}
        business_config["config"] = exec_config
        env = exec_config.get("Env") or []
        env = with_env(env, "BIZ_ID", str(i))
        env = with_env(env, "DISABLE_BROWSER", "true")
        for name, value in args.env:
            env = with_env(env, name, value)
        exec_config["Env"] = env
        business_config.setdefault("rootfs", {"type": "layers", "diff_ids": []})
        business_config["rootfs"]["diff_ids"] = list(business_config["rootfs"].get("diff_ids") or []) + [
            diff_id for _, _, diff_id in added
        ]
        history = list(business_config.get("history") or [])
        history += [
            {"created": "1970-01-01T00:00:00Z", "created_by": f"aio-business-images: business {i}"} for _ in added
        ]
        business_config["history"] = history
        config_digest, config_size = write_blob(
            args.out, json.dumps(business_config, sort_keys=True, separators=(",", ":")).encode()
        )
        business_manifest = copy.deepcopy(manifest)
        business_manifest["config"] = dict(manifest["config"], digest=config_digest, size=config_size)
        business_manifest["layers"] = layers + [
            {"mediaType": last_media or GZIP_LAYER_MEDIA, "digest": digest, "size": size} for digest, size, _ in added
        ]
        manifest_digest, manifest_size = write_blob(
            args.out, json.dumps(business_manifest, sort_keys=True, separators=(",", ":")).encode()
        )
        name = f"biz-{i}"
        index_entry = {
            "mediaType": manifest_media,
            "digest": manifest_digest,
            "size": manifest_size,
            "annotations": {REF_NAME: name},
        }
        if source_entry.get("platform"):
            index_entry["platform"] = source_entry["platform"]
        index_entries.append(index_entry)
        described.append(
            {
                "name": name,
                "id": str(i),
                "manifest_digest": manifest_digest,
                "config_digest": config_digest,
                "layer_digest": layer_digest,
                "layer_size": layer_size,
                "diff_id": diff_id,
                "further_layers": [digest for digest, _, _ in added[1:]],
            }
        )
    index = {"schemaVersion": 2, "mediaType": INDEX_MEDIA, "manifests": index_entries}
    with open(os.path.join(args.out, "index.json.partial"), "w") as handle:
        json.dump(index, handle, sort_keys=True, separators=(",", ":"))
    os.rename(os.path.join(args.out, "index.json.partial"), os.path.join(args.out, "index.json"))

    # No path: the description keys a cache of the templates built from it.
    description = {
        "aio": {"name": "aio", "manifest_digest": source_entry["digest"], "layers": len(layers)},
        "count": args.count,
        "data_mib": args.data_mib,
        "env": [f"{name}={value}" for name, value in args.env],
        "business_port": BUSINESS_PORT,
        "images": described,
    }
    text = json.dumps(description, indent=2, sort_keys=True)
    if args.description:
        with open(args.description + ".partial", "w") as handle:
            handle.write(text + "\n")
        os.rename(args.description + ".partial", args.description)
    print(text)


if __name__ == "__main__":
    main()
