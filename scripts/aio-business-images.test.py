#!/usr/bin/env python3
"""Tests of the business images over a stand-in for the application image."""

import gzip
import hashlib
import io
import json
import os
import subprocess
import sys
import tarfile
import tempfile
import unittest

SCRIPTS = os.path.dirname(os.path.abspath(__file__))


def tar(name, text):
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w") as out:
        info = tarfile.TarInfo(name)
        info.size = len(text)
        out.addfile(info, io.BytesIO(text))
    return raw.getvalue()


def blob(layout, data):
    digest = hashlib.sha256(data).hexdigest()
    os.makedirs(os.path.join(layout, "blobs", "sha256"), exist_ok=True)
    with open(os.path.join(layout, "blobs", "sha256", digest), "wb") as out:
        out.write(data)
    return {"digest": f"sha256:{digest}", "size": len(data)}


def read(layout, digest):
    with open(os.path.join(layout, "blobs", *digest.split(":")), "rb") as text:
        return text.read()


class Images(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp()
        self.addCleanup(subprocess.run, ["rm", "-rf", self.dir], check=True)
        self.source = os.path.join(self.dir, "source")
        layer = tar("etc/base", b"base")
        config = {
            "config": {"Env": ["PATH=/bin", "DISABLE_BROWSER=false"]},
            "rootfs": {"type": "layers", "diff_ids": ["sha256:" + hashlib.sha256(layer).hexdigest()]},
        }
        gz = "application/vnd.oci.image.layer.v1.tar+gzip"
        manifest = {
            "schemaVersion": 2,
            "config": {"mediaType": "application/vnd.oci.image.config.v1+json",
                       **blob(self.source, json.dumps(config).encode())},
            "layers": [{"mediaType": gz, **blob(self.source, gzip.compress(layer))}],
        }
        entry = {"mediaType": "application/vnd.oci.image.manifest.v1+json",
                 **blob(self.source, json.dumps(manifest).encode())}
        with open(os.path.join(self.source, "index.json"), "w") as out:
            json.dump({"schemaVersion": 2, "manifests": [entry]}, out)

    def images(self, *options, count=2):
        """The manifest and the config of each business."""
        out = os.path.join(self.dir, "out")
        subprocess.run(["rm", "-rf", out], check=True)
        done = subprocess.run(
            [sys.executable, os.path.join(SCRIPTS, "aio-business-images.py"), "--layout", self.source,
             "--out", out, "--count", str(count), "--data-mib", "1", *options],
            capture_output=True, text=True, check=False)
        if done.returncode != 0:
            raise ValueError(done.stderr)
        images = []
        for image in json.loads(done.stdout)["images"]:
            manifest = json.loads(read(out, image["manifest_digest"]))
            images.append((manifest, json.loads(read(out, manifest["config"]["digest"])), out))
        return images

    def test_a_later_value_of_a_name_stands_once(self):
        for _, config, _ in self.images("--env", "A=1", "--env", "DISABLE_VNC=true", "--env", "A=2"):
            env = config["config"]["Env"]
            self.assertEqual([item for item in env if item.startswith("A=")], ["A=2"])
            self.assertIn("DISABLE_VNC=true", env)
            self.assertEqual([item for item in env if item.startswith("DISABLE_BROWSER=")], ["DISABLE_BROWSER=true"])
        for wrong in ["A", "=1", "BIZ_ID=7"]:
            with self.assertRaises(ValueError):
                self.images("--env", wrong)

    def test_a_file_is_a_layer_of_its_business_alone(self):
        files = os.path.join(self.dir, "files")
        os.mkdir(files)
        layer = tar("work/input", b"recorded")
        with open(os.path.join(files, "1-input.tar.gz"), "wb") as out:
            out.write(gzip.compress(layer))
        (first, _, _), (second, config, out) = self.images("--files", files)
        self.assertEqual((len(first["layers"]), len(second["layers"])), (2, 3))
        self.assertEqual(gzip.decompress(read(out, second["layers"][2]["digest"])), layer)
        self.assertEqual(config["rootfs"]["diff_ids"][2], "sha256:" + hashlib.sha256(layer).hexdigest())
        self.assertEqual(len(config["rootfs"]["diff_ids"]), len(second["layers"]))
        # A file of a business that is not made would be missed in no image.
        with self.assertRaises(ValueError):
            self.images("--files", files, count=1)

    def test_a_changed_file_is_another_set_of_files(self):
        def digest():
            return subprocess.run(
                ["bash", "-c", 'source "$1"; aio_files_digest "$2"', "-", os.path.join(SCRIPTS, "aio-templates.sh"),
                 self.dir + "/files"], capture_output=True, text=True, check=True).stdout.strip()

        os.mkdir(self.dir + "/files")
        path = self.dir + "/files/0-a.tar.gz"
        with open(path, "w") as out:
            out.write("one")
        one = digest()
        self.assertEqual((len(one), digest()), (64, one))
        with open(path, "w") as out:
            out.write("two")
        two = digest()
        os.rename(path, self.dir + "/files/0-b.tar.gz")
        self.assertEqual(len({one, two, digest()}), 3)


if __name__ == "__main__":
    unittest.main()
