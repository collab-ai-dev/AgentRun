#!/usr/bin/env bash
# Layered publication on one standalone node.
#
# The --oci layout's one image is extended offline by one layer (with --layers 2: a file added
# under /opt/agentrun-layered and a whiteout of /etc/issue), produced into an overlay root over the
# original image as its base, with /srv a direct subtree of the writable disk, and encoded. A
# sandbox of it is then published again and again through the node's own route:
#
#   served      published from the drive-booted source
#   (restart)   [remote_block] lower_dax = "on", the version registered; its lower is a mapping
#   flat        published from a sandbox of `served`, through the cut of a disk that is a file
#   (restart)   every decoded image outlives it; a sandbox of each version shows what its source
#               wrote and removed, its /srv on the writable disk, no deleted secret, every layer
#   gen-1..N    each published from a sandbox of the one before, the node restarted to register
#               it; a version holds at most four layers, the change of a publication at the bound
#               folds into the top layer, and layers 1 to 3 keep their digests at the bound
#
# Before each publication the source writes 4 MiB of a random token to a file, syncs, deletes it
# and syncs again: the token must be on the source's disk (else the check means nothing) and on no
# published version's, because the guest sweeps every free extent before a publication.
#
# Every step is a PASS or FAIL line of <report>/summary.txt; the last line is the RESULT. The exit
# status is 1 when any step failed. A missing precondition ends the run at once.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 1
# shellcheck source=acceptance-lib.sh
source scripts/acceptance-lib.sh
# shellcheck source=acceptance-env.sh
source scripts/acceptance-env.sh

usage() {
  cat >&2 <<'EOF'
usage: scripts/overlay-template-acceptance.sh --image FILE --mount DIR --oci LAYOUT
         [--layers 1|2] [--generations N] [--remove PATH] [--template-size SIZE]
         [--tools IMAGE] [--firecracker BINARY] [--kernel VMLINUX]
         [--probe-v4 HOST:PORT] [--probe-v6 [ADDR]:PORT] [--dns-resolver ADDR:PORT]
         [--size SIZE] [--port-base PORT] [--report-dir DIR] [--no-build]

  --image FILE         scratch filesystem image to create; must not exist
  --mount DIR          where it is mounted; absent or empty, at most 46 bytes
  --oci LAYOUT         an OCI layout holding exactly one image (a distribution with a shell)
  --layers N           1: the image alone; 2: one more layer added offline (2)
  --generations N      versions published again past `flat` (5)
  --remove PATH        a directory every source removes before its publication (/usr/share/doc)
  --template-size SIZE the template's writable disk (2G)
  --size SIZE          scratch filesystem size (24G)
  --port-base PORT     node API; +1 the node ingress; +2 checked free (2720 + 1000 x slot)
EOF
  exit 2
}

image=
mount_dir=
firecracker="${AGENTRUN_FIRECRACKER:-}"
kernel="${AGENTRUN_KERNEL:-}"
tools="${AGENTRUN_TOOLS:-}"
probe_v4="${AGENTRUN_PROBE_V4:-}"
probe_v6="${AGENTRUN_PROBE_V6:-}"
dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
oci=
layers=2
generations=5
remove=/usr/share/doc
template_size=2G
size=24G
port_base=
report_dir=
no_build=0

while (($#)); do
  case "$1" in
    --image) image="${2:-}"; shift 2 || usage ;;
    --mount) mount_dir="${2:-}"; shift 2 || usage ;;
    --firecracker) firecracker="${2:-}"; shift 2 || usage ;;
    --kernel) kernel="${2:-}"; shift 2 || usage ;;
    --tools) tools="${2:-}"; shift 2 || usage ;;
    --probe-v4) probe_v4="${2:-}"; shift 2 || usage ;;
    --probe-v6) probe_v6="${2:-}"; shift 2 || usage ;;
    --dns-resolver) dns_resolver="${2:-}"; shift 2 || usage ;;
    --oci) oci="${2:-}"; shift 2 || usage ;;
    --layers) layers="${2:-}"; shift 2 || usage ;;
    --generations) generations="${2:-}"; shift 2 || usage ;;
    --remove) remove="${2:-}"; shift 2 || usage ;;
    --template-size) template_size="${2:-}"; shift 2 || usage ;;
    --size) size="${2:-}"; shift 2 || usage ;;
    --port-base) port_base="${2:-}"; shift 2 || usage ;;
    --report-dir) report_dir="${2:-}"; shift 2 || usage ;;
    --no-build) no_build=1; shift ;;
    *) usage ;;
  esac
done

acc_slot_claim 1
[[ -n "${port_base}" ]] || port_base=$(acc_slot_port 2720)
[[ -n "${image}" && -n "${mount_dir}" && -n "${firecracker}" && -n "${kernel}" && -n "${tools}" ]] || usage
[[ -n "${probe_v4}" && -n "${probe_v6}" && -n "${dns_resolver}" && -n "${oci}" ]] || usage
[[ "${port_base}" =~ ^[0-9]+$ ]] && (( port_base > 0 && port_base + 2 < 65536 )) || usage
[[ "${layers}" == 1 || "${layers}" == 2 ]] || usage
[[ "${generations}" =~ ^[0-9]+$ ]] || usage
[[ "${remove}" == /* && "${remove}" != / ]] || usage
acc_args_checked

[[ -n "${report_dir}" ]] || report_dir=$(mktemp -d /tmp/overlay-template-acceptance.XXXXXX)
acc_report_init "${report_dir}"
node_port=${port_base}
ingress_port=$((port_base + 1))
endpoint="http://127.0.0.1:${node_port}"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"
config="${mount_dir}/config"
secrets="${mount_dir}/secrets"
node_toml="${config}/node.toml"
origin_id=accept-origin
origin_root="${mount_dir}/origin"
versions="${report_dir}/versions"

# The producer and the node both need root.
acc_require_host curl openssl python3 fuser ss mount df
acc_require_agentrun_runtime "${firecracker}" "${kernel}"
firecracker="${ACC_FIRECRACKER}"
kernel="${ACC_KERNEL}"
acc_require_file "--tools" "${tools}"
acc_require_file "--tools manifest" "${tools}.manifest"
acc_require_file "--oci" "${oci}/index.json"
grep -qE '^guest_roots=.*overlay' "${tools}.manifest" \
  || acc_die "the tools drive boots no overlay root; build one from this source"
acc_require_socket_fit "${mount_dir}"
for port in "${node_port}" "${ingress_port}" "$((port_base + 2))"; do
  acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
done
for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  acc_reachable "${target}" || acc_die "${target} is not reachable; creates would be refused"
done
if (( ! no_build )); then
  cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-cli > "${report_dir}/build.log" 2>&1 \
    || acc_die "release build failed: $(tail -n 3 "${report_dir}/build.log" | tr '\n' ' ')"
fi

teardown() {
  acc_stop_checked node
  acc_kill_on_scratch "${firecracker}"
  acc_close_backings "${mount_dir}/run"
  acc_stop_checked node-remote
  acc_stop_checked node-net
  [[ -d "${mount_dir}/config" ]] && cp -r "${mount_dir}/config" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${firecracker}"
  acc_cgroup_tree_destroy "${report_dir}/node.log"
  acc_native_net_destroy "${report_dir}/node.log"
  local unported
  if unported="$(acc_unported_list)"; then
    acc_note "not yet ported: ${unported}"
  fi
  if (( ACC_FAILURES > 0 )); then
    acc_note "RESULT  ${ACC_FAILURES} step(s) failed; report in ${report_dir}"
    exit 1
  fi
  acc_note "RESULT  overlay-template acceptance passed; report in ${report_dir}"
  exit 0
}

acc_scratch_create "${image}" "${mount_dir}" "${size}"
trap teardown EXIT
mkdir -p "${mount_dir}/node" "${mount_dir}/artifacts" "${secrets}" "${config}" "${mount_dir}/templates" \
  "${origin_root}/blobs" "${mount_dir}/versions" "${versions}"
chmod 0700 "${secrets}"

env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR="${mount_dir}/node" AGENTRUN_ARTIFACT_ROOT="${mount_dir}/artifacts" \
  scripts/doctor.sh > "${report_dir}/doctor.log" 2>&1 \
  || acc_die "scripts/doctor.sh failed: $(grep FAIL "${report_dir}/doctor.log" | tr '\n' ' ')"

acc_stage_tools "${tools}" "${mount_dir}"
for secret in admin-token control-token tenant-token ingress-forwarding-key; do
  acc_secret "${secrets}/${secret}"
done
cp deploy/deny.always.example "${config}/deny.always"
: > "${config}/internal-allow.list"
printf 'kind = "filesystem"\nid = "%s"\nroot = "%s"\n' "${origin_id}" "${origin_root}" > "${config}/origin.toml"

# --- the drill's own documents, in one program on the scratch ----------------------------------

drill_py="${mount_dir}/drill.py"
cat > "${drill_py}" <<'PY'
"""The overlay drill's documents: the derived layout, the publication's request and source
records, the checks of a publication, and a published version laid out as a node file reads it."""
import hashlib
import io
import json
import os
import sys
import tarfile

REF = "org.opencontainers.image.ref.name"
SUBJECT = "io.containerd.manifest.subject"
OCI_MANIFEST = "application/vnd.oci.image.manifest.v1+json"
INDEXES = ("application/vnd.oci.image.index.v1+json",
           "application/vnd.docker.distribution.manifest.list.v2+json")


def load(path):
    with open(path) as handle:
        return json.load(handle)


def dump(obj, path):
    with open(path + ".partial", "w") as handle:
        json.dump(obj, handle, indent=2, sort_keys=True)
    os.rename(path + ".partial", path)


def blob(layout, digest):
    algorithm, _, hexdigest = digest.partition(":")
    return os.path.join(layout, "blobs", algorithm, hexdigest)


def put(layout, data):
    digest = "sha256:" + hashlib.sha256(data).hexdigest()
    if not os.path.exists(blob(layout, digest)):
        with open(blob(layout, digest), "wb") as handle:
            handle.write(data)
    return digest, len(data)


def tar_entry(name, kind, mode, size=0):
    info = tarfile.TarInfo(name)
    info.type = kind
    info.mode = mode
    info.size = size
    info.mtime = 0
    info.uid = info.gid = 0
    return info


def derive(layout):
    """Extends the layout's one image by one uncompressed layer, named `layered`; prints the
    original's ref name (`base` where it had none)."""
    index = load(os.path.join(layout, "index.json"))
    entries = [m for m in index["manifests"] if SUBJECT not in (m.get("annotations") or {})]
    if len(entries) != 1:
        sys.exit(f"the layout holds {len(entries)} images, not one")
    index["manifests"] = entries
    entry = entries[0]
    if entry.get("mediaType") in INDEXES:
        sys.exit("the layout's image is an index of platforms; save one platform")
    annotations = entry.setdefault("annotations", {})
    base = annotations.get(REF) or "base"
    annotations[REF] = base
    manifest = load(blob(layout, entry["digest"]))
    config = load(blob(layout, manifest["config"]["digest"]))
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w", format=tarfile.PAX_FORMAT) as tar:
        tar.addfile(tar_entry("opt/", tarfile.DIRTYPE, 0o755))
        tar.addfile(tar_entry("opt/agentrun-layered/", tarfile.DIRTYPE, 0o755))
        hello = b"layered\n"
        tar.addfile(tar_entry("opt/agentrun-layered/hello", tarfile.REGTYPE, 0o644, len(hello)), io.BytesIO(hello))
        tar.addfile(tar_entry("etc/.wh.issue", tarfile.REGTYPE, 0o644))
    # An uncompressed tar: its digest and its diff-id are one.
    digest, size = put(layout, buffer.getvalue())
    config.setdefault("rootfs", {"type": "layers", "diff_ids": []})["diff_ids"].append(digest)
    config.setdefault("history", []).append(
        {"created": "1970-01-01T00:00:00Z", "created_by": "overlay-template-acceptance: one layer added offline"}
    )
    config_digest, config_size = put(layout, json.dumps(config).encode())
    manifest["config"] = dict(manifest["config"], digest=config_digest, size=config_size)
    manifest["layers"].append({"mediaType": "application/vnd.oci.image.layer.v1.tar", "digest": digest, "size": size})
    manifest_digest, manifest_size = put(layout, json.dumps(manifest).encode())
    layered = {
        "mediaType": entry.get("mediaType") or manifest.get("mediaType") or OCI_MANIFEST,
        "digest": manifest_digest,
        "size": manifest_size,
        "annotations": {REF: "layered"},
    }
    if entry.get("platform"):
        layered["platform"] = entry["platform"]
    index["manifests"].append(layered)
    dump(index, os.path.join(layout, "index.json"))
    print(base)


def record(artifact_id, digest, origin, durable, copies, lowers, tools):
    return {
        "artifact_id": artifact_id,
        "manifest_digest": digest,
        "origin": origin,
        "durable_location": durable,
        "copies": [{"name": c["name"], "copy": c["copy"]} for c in copies],
        "lower_manifests": lowers,
        "backend": "firecracker",
        "startups": [],
        "level": "head",
        "flat_disk": False,
        "flat_memory": False,
        "runtime": {},
        "tools": tools,
    }


def pinned_tools(upload):
    """The tools image every version of the drill pins: the one image of the tools upload."""
    images = load(upload)["images"]
    if len(images) != 1:
        sys.exit(f"the tools upload names {len(images)} images, not one")
    return images[0]


def source_of_upload(registration, tools, out):
    """The source record of the drive-booted version, from the upload's report."""
    reg = load(registration)
    origin = reg["origin"]
    durable = reg.get("durable_location") or f"origin://{origin}/objects/{reg['root']['name']}.{reg['root']['copy']}"
    dump(record(reg["manifest"]["artifact_id"], reg["manifest_digest"], origin, durable,
                reg["copies"], reg.get("lower_manifests") or [], pinned_tools(tools)), out)


def source_of_publication(published, origin, tools, out):
    """The source record of a published version, from its publication's report."""
    pub = load(published)
    dump(record(pub["manifest"]["artifact_id"], pub["manifest_digest"], origin, pub["durable_location"],
                pub["copies"], pub.get("lower_manifests") or [], pinned_tools(tools)), out)


def request(sandbox, source, request_id, operation_id, snapshot_hex, version_hex, origin, out):
    tenant = sandbox.split("-")[1]
    body = {
        "mutation": {
            "request_id": request_id,
            "operation_id": operation_id,
            "operation_digest": "sha256:" + hashlib.sha256(operation_id.encode()).hexdigest(),
            "tenant_id": tenant,
        },
        "sandbox_id": sandbox,
        "object_compression": "lz4",
        "origin": origin,
        "source": load(source),
        "startup": {
            "snapshot_artifact_id": f"art1-{tenant}-{snapshot_hex}",
            "version_artifact_id": f"art1-{tenant}-{version_hex}",
            "snapshot_of": "version",
        },
    }
    dump(body, out)
    print(body["startup"]["snapshot_artifact_id"])


def lowers(published):
    for image in load(published)["images"]:
        if image["role"] == "lower":
            print(image["manifest_digest"])


def published_as(published, source_layers, snapshot, blobs):
    """One verdict line a check: `PASS <what>` or `FAIL <what>`."""
    pub = load(published)
    with open(source_layers) as handle:
        source = [line.strip() for line in handle if line.strip()]
    root = os.path.join(blobs, pub["manifest_digest"])
    print(("PASS" if os.path.isfile(root) else "FAIL") + f" the root manifest is in blobs/ ({pub['manifest_digest']})")
    layers = [i["manifest_digest"] for i in pub["images"] if i["role"] == "lower"]
    kept = min(len(source), 3)
    new = layers[-1] if layers else None
    expected_count = min(len(source) + 1, 4)
    good = (
        len(layers) == expected_count
        and layers[:kept] == source[:kept]
        and new is not None
        and new not in source
    )
    shape = "the first three and a new fourth" if len(source) >= 4 else f"the source's {len(source)} and a new one"
    print(("PASS" if good else "FAIL") + f" its layers are {shape} ({len(layers)} layers)")
    states = " ".join(
        f"{i['role']} {i['filesystem']} {i.get('object_compression') or 'unwritten'};" for i in pub["images"]
    )
    want = "metadata erofs lz4;" + " lower erofs unwritten;" * kept + " lower erofs lz4; upper ext4 lz4;"
    print(("PASS" if states == want else "FAIL") + f" each image as the node states it: {states}"
          + ("" if states == want else f" (expected {want})"))
    startup = (pub.get("startup") or {}).get("artifact_id")
    print(("PASS" if startup == snapshot else "FAIL") + f" its sealed startup snapshot is {startup} (asked {snapshot})")


def canonical(manifest):
    """A manifest's one encoding: these keys in this order, no spaces."""
    ordered = {
        "version": manifest["version"],
        "artifact_id": manifest["artifact_id"],
        "kind": manifest["kind"],
        "tenant_id": manifest["tenant_id"],
        "parent": manifest.get("parent"),
        "blobs": [
            {"name": b["name"], "digest": b["digest"], "size": b["size"], "media_type": b["media_type"]}
            for b in manifest["blobs"]
        ],
    }
    return json.dumps(ordered, separators=(",", ":"), ensure_ascii=False).encode()


def lay_out(published, origin_root, dest):
    """A published version as a node file reads it: each object's copy hard-linked to
    blobs/<name>, each manifest in its canonical encoding under its digest."""
    pub = load(published)
    blobs = os.path.join(dest, "blobs")
    os.makedirs(blobs, exist_ok=True)
    for copy in pub["copies"]:
        source = os.path.join(origin_root, "objects", f"{copy['name']}.{copy['copy']}")
        target = os.path.join(blobs, copy["name"])
        if not os.path.exists(target):
            os.link(source, target)
    for manifest in [pub["manifest"]] + list(pub.get("lower_manifests") or []):
        data = canonical(manifest)
        digest = "sha256:" + hashlib.sha256(data).hexdigest()
        with open(os.path.join(blobs, digest), "wb") as handle:
            handle.write(data)
    root = "sha256:" + hashlib.sha256(canonical(pub["manifest"])).hexdigest()
    if root != pub["manifest_digest"]:
        sys.exit(f"the version's manifest encodes to {root}, not {pub['manifest_digest']}")
    print(os.path.join(blobs, root))


def at_bound(*files):
    """Layers 1 to 3 of every version at the bound of four are the same."""
    heads = set()
    for path in files:
        with open(path) as handle:
            layers = [line.strip() for line in handle if line.strip()]
        if len(layers) == 4:
            heads.add(tuple(layers[:3]))
    print(len(heads))


COMMANDS = {
    "derive": derive,
    "source-of-upload": source_of_upload,
    "source-of-publication": source_of_publication,
    "request": request,
    "lowers": lowers,
    "published-as": published_as,
    "lay-out": lay_out,
    "at-bound": at_bound,
}

if __name__ == "__main__":
    COMMANDS[sys.argv[1]](*sys.argv[2:])
PY
drill() { python3 -I "${drill_py}" "$@"; }

# --- the producer and the encoder ---------------------------------------------------------------

produced="${mount_dir}/templates/overlay"
if (( layers == 2 )); then
  cp -r --reflink=auto "${oci}" "${mount_dir}/layout"
  base_ref=$(drill derive "${mount_dir}/layout") || acc_die "the layout was not extended: ${base_ref}"
  acc_note "the image extended offline by one layer, named layered over ${base_ref}"
  producer=(--layout "${mount_dir}/layout" --reference layered --base "${base_ref}")
else
  producer=(--layout "${oci}")
fi
started=$(acc_now_ms)
# agentrun-oci-template makes EROFS layers only and takes no --filesystem.
"${bin}/agentrun-oci-template" "${producer[@]}" --size "${template_size}" --direct /srv:0:0:755 \
  --output "${produced}" > "${report_dir}/produce.json" 2> "${report_dir}/produce.log" \
  || acc_die "the producer failed: $(tail -n 2 "${report_dir}/produce.log" | tr '\n' ' ')"
acc_pass "produced in $(($(acc_now_ms) - started)) ms ($(acc_json "${report_dir}/produce.json" image_layers) image layers, $(acc_json "${report_dir}/produce.json" entries) entries)"
acc_expect "the producer wrote the loopback names in /etc/hosts" written "$(acc_json "${report_dir}/produce.json" hosts)"
produced_layers=$(python3 -I -c 'import json, sys; print(len(json.load(open(sys.argv[1]))["layers"]))' "${report_dir}/produce.json")
acc_expect "the template's EROFS layers" "${layers}" "${produced_layers}"
for erofs in "${produced}"/*.erofs; do
  acc_expect "$(basename "${erofs}") is whole 2 MiB units" 0 "$(( $(stat -c %s "${erofs}") % 2097152 ))"
done
encode=(--layer "${produced}/lower.erofs")
if (( layers == 2 )); then
  encode+=(--layer "${produced}/layer-2.erofs" --metadata "${produced}/metadata.erofs")
fi
started=$(acc_now_ms)
"${bin}/agentrun-remote-image" encode-overlay "${encode[@]}" --upper "${produced}/upper.ext4" --direct /srv \
  --out "${origin_root}/blobs" --tenant "${ACC_OVERLAY_TENANT:-accept01}" \
  > "${report_dir}/encode.json" 2> "${report_dir}/encode.log" \
  || acc_die "the encoder failed: $(tail -n 2 "${report_dir}/encode.log" | tr '\n' ' ')"
source_digest=$(acc_json "${report_dir}/encode.json" manifest_digest)
acc_pass "encoded in $(($(acc_now_ms) - started)) ms: ${source_digest}"
python3 -I -c 'import json, sys
for i in json.load(open(sys.argv[1]))["images"]:
    print(i["role"], i["manifest_digest"], i["virtual_size"])' "${report_dir}/encode.json" > "${report_dir}/encoded-images.txt"
awk '$1 == "overlay_lower" { print $2 }' "${report_dir}/encoded-images.txt" > "${versions}/overlay.layers"

# --- the node -----------------------------------------------------------------------------------

# The shipped example names a production host: a TLS identity, its disks as volumes, a host
# reserve larger than a scratch, its own paths and addresses. A drill's node serves cleartext on
# loopback and keeps everything it writes on its scratch.
data_dir_of() { # <toml>
  python3 -I -c 'import sys, tomllib; c = tomllib.load(open(sys.argv[1], "rb"))["node"]; print((c.get("data_dirs") or [c["system_dir"]])[0])' "$1"
}
local_node_edits() { # <toml>
  local toml="$1" data
  data=$(data_dir_of "${toml}")
  acc_toml_set "${toml}" api transport '"loopback-cleartext"'
  acc_toml_set "${toml}" api advertise "\"127.0.0.1:${node_port}\""
  acc_toml_drop "${toml}" tls
  acc_toml_set "${toml}" network.ingress transport '"loopback-cleartext"'
  acc_toml_drop "${toml}" network.ingress.tls
  acc_toml_set "${toml}" network internal_allow_file "\"${config}/internal-allow.list\""
  acc_toml_set "${toml}" network.audit file "\"${mount_dir}/run/net/egress-audit.jsonl\""
  acc_toml_drop "${toml}" capacity.disk.volumes
  acc_toml_set "${toml}" capacity.disk node_reserve_mib 0
  acc_toml_set "${toml}" hydration dirs "[\"${data}/hydrated\"]"
  acc_toml_set "${toml}" remote_block sparse_cache_dir "\"${data}/sparse-chunks\""
  acc_toml_set "${toml}" remote_block.range_provider enabled false
  acc_toml_drop "${toml}" mounts
}
template_table() { # <toml> <name> <manifest path>
  printf '\n[template.artifacts.%s]\nbackend = "firecracker"\nmounts = []\n\n[template.artifacts.%s.remote_rootfs]\nmanifest_path = "%s"\n' \
    "$2" "$2" "$3" >> "$1"
}

cp deploy/agentrund.example.toml "${node_toml}"
acc_node_dirs "${node_toml}" "${mount_dir}/node"
acc_toml_set "${node_toml}" node run_dir "\"${mount_dir}/run\""
acc_toml_set "${node_toml}" api listen "\"127.0.0.1:${node_port}\""
acc_toml_set "${node_toml}" vmm.firecracker binary "\"$(readlink -f "${firecracker}")\""
acc_toml_set "${node_toml}" vmm.firecracker kernel "\"$(readlink -f "${kernel}")\""
acc_toml_set "${node_toml}" vmm tools_drive "\"$(readlink -f "${ACC_TOOLS}")\""
acc_toml_set "${node_toml}" artifact_storage root "\"${mount_dir}/artifacts\""
acc_toml_set "${node_toml}" artifact_storage.origin kind '"filesystem"'
acc_toml_set "${node_toml}" artifact_storage.origin id "\"${origin_id}\""
acc_toml_set "${node_toml}" artifact_storage.origin root "\"${origin_root}\""
acc_toml_drop "${node_toml}" template.artifacts
# The drive-booted source boots its images as drives; the example's automatic choice maps them as
# pmem on a node that holds them decoded. The restart below turns the mapping on.
acc_toml_set "${node_toml}" remote_block lower_dax '"off"'
acc_toml_set "${node_toml}" network deny_always_file "\"${config}/deny.always\""
acc_toml_set "${node_toml}" network.ingress listen "\"127.0.0.1:${ingress_port}\""
acc_toml_set "${node_toml}" network.ingress advertise "\"127.0.0.1:${ingress_port}\""
acc_toml_set "${node_toml}" network.ingress forwarded_metadata_key_file "\"${secrets}/ingress-forwarding-key\""
acc_toml_set "${node_toml}" network.native dns_resolver "\"${dns_resolver}\""
acc_native_plane "${node_toml}"
acc_slot_node "${node_toml}" node1
acc_toml_set "${node_toml}" network.probes ipv4_endpoint "\"${probe_v4}\""
acc_toml_set "${node_toml}" network.probes ipv6_endpoint "\"${probe_v6}\""
acc_toml_set "${node_toml}" auth admin_token_file "\"${secrets}/admin-token\""
acc_toml_set "${node_toml}" auth control_token_file "\"${secrets}/control-token\""
acc_ticket_keys "${node_toml}" "${secrets}"
acc_toml_drop "${node_toml}" auth.tenants
local_node_edits "${node_toml}"
printf '\n[[auth.tenants]]\nname = "accept01"\ntoken_file = "%s"\n' "${secrets}/tenant-token" >> "${node_toml}"
template_table "${node_toml}" overlay "${origin_root}/blobs/${source_digest}"
acc_toml_valid "${node_toml}" || acc_die "the node file does not parse"
data_dir=$(data_dir_of "${node_toml}")

check_node_file() {
  acc_toml_valid "${node_toml}" || acc_die "the node file does not parse"
  "${bin}/agentrund" --config "${node_toml}" --check > "${report_dir}/check.log" 2>&1 \
    || acc_die "agentrund refuses the configuration: $(tail -n 2 "${report_dir}/check.log" | tr '\n' ' ')"
}
start_control() {
  acc_start_node node "${report_dir}/node.log" env RUST_LOG=agentrun=info,warn "${bin}/agentrund" --config "${node_toml}"
  acc_wait_port "${node_port}" node 240 \
    || acc_die "the node did not listen: $(tail -n 3 "${report_dir}/node.log" | tr '\n' ' ')"
  acc_wait_ready "${node_port}" node 240 \
    || acc_die "the node did not become ready: $(tail -n 3 "${report_dir}/node.log" | tr '\n' ' ')"
}
restarts=0
restart_control() { # <why>: the control process alone; its guests and the other two run on
  restarts=$((restarts + 1))
  acc_stop_checked node
  cp "${report_dir}/node.log" "${report_dir}/node.before-restart-${restarts}.log" 2>/dev/null
  check_node_file
  start_control
  acc_note "the control process restarted: $1"
}

check_node_file
acc_start_remote node "${report_dir}/remote.log" "${bin}/agentrund" "${node_toml}"
acc_wait_remote "${mount_dir}/run" node-remote 120 \
  || acc_die "the remote process did not serve: $(tail -n 3 "${report_dir}/remote.log" | tr '\n' ' ')"
acc_start_net node "${report_dir}/net.log" "${bin}/agentrund" "${node_toml}"
acc_wait_net "${mount_dir}/run" node-net 60 \
  || acc_die "the network process did not bind: $(tail -n 3 "${report_dir}/net.log" | tr '\n' ' ')"
start_control

# --- helpers ------------------------------------------------------------------------------------

cli() { # <token-file> <arguments...>
  local token="$1"
  shift
  "${bin}/agentrun" --endpoint "${endpoint}" --token-file "${token}" "$@"
}
tenant() { cli "${secrets}/tenant-token" sandbox "$@"; }
sandbox_id() { grep -oE "ar1-[0-9a-z]{8}-[0-9a-z]{25}-[0-9a-z]{8}" | head -1; }
succeeds() { # <description> <command...>
  local description="$1"
  shift
  if "$@" >> "${report_dir}/cli.log" 2>&1; then acc_pass "${description}"; else acc_fail "${description}"; fi
}
control() { # <method> <path> [JSON body file]: the node's own routes, as the control credential
  curl -sS --fail-with-body -X "$1" -H "Authorization: Bearer $(cat "${secrets}/control-token")" \
    -H "content-type: application/json" ${3:+--data-binary "@$3"} "${endpoint}$2"
}
verdicts() { # turns `PASS text` / `FAIL text` lines on stdin into steps
  local verdict text
  while read -r verdict text; do
    case "${verdict}" in
      PASS) acc_pass "$1: ${text}" ;;
      *) acc_fail "$1: ${text}" ;;
    esac
  done
}

creates=0
created=
created_json=
create() { # <template>: sets `created` to the new sandbox's ID (empty when none was made)
  creates=$((creates + 1))
  created_json="${report_dir}/create-${creates}.json"
  tenant create --template "$1" --vcpus 1 --mem-mib 512 -o json > "${created_json}" 2>> "${report_dir}/cli.log"
  created=$(sandbox_id < "${created_json}")
}
guest() { # <sandbox> <shell script>: run by the image's own shell
  tenant exec "$1" -- /bin/sh -c "$2" 2>> "${report_dir}/cli.log"
}
mount_row() { # <mounts text> <point>: "<source> <type> <options>" of the topmost mount there
  awk -v point="$2" '$2 == point { row = $1 " " $3 " " $4 } END { print row }' <<< "$1"
}
lower_of() { # <sandbox>: the lower's device and whether it is mapped
  local row
  row=$(mount_row "$(guest "$1" 'cat /proc/self/mounts')" /run/agentrun-storage/lower)
  case " ${row##* } " in
    *dax=always*|*,dax,*|*" dax "*) printf '%s direct\n' "${row%% *}" ;;
    *) printf '%s cached\n' "${row%% *}" ;;
  esac
}
expected_view() {
  if (( layers == 2 )); then echo "layered absent"; else echo "no-layer present"; fi
}
view_of() { # <sandbox>
  guest "$1" 'cat /opt/agentrun-layered/hello 2>/dev/null || echo no-layer; if [ -e /etc/issue ]; then echo present; else echo absent; fi' \
    | tr '\n' ' ' | sed 's/ $//'
}

# The sandbox's view of its root: the overlay, the lower, the added layer, /srv on the writable
# disk, and no access times.
check_root() { # <label> <sandbox> <expected lower>
  local label="$1" id="$2" mounts point
  mounts=$(guest "${id}" 'cat /proc/self/mounts')
  acc_expect "${label}: its root" "overlay overlay" "$(mount_row "${mounts}" / | cut -d' ' -f1-2)"
  acc_expect "${label}: its lower" "$3" "$(lower_of "${id}")"
  acc_expect "${label}: its view of the layers" "$(expected_view)" "$(view_of "${id}")"
  acc_expect "${label}: /srv" "/dev/vdb ext4" "$(mount_row "${mounts}" /srv | cut -d' ' -f1-2)"
  for point in / /run/agentrun-storage/root /srv; do
    case ",$(mount_row "${mounts}" "${point}" | cut -d' ' -f3)," in
      *,noatime,*) acc_pass "${label}: ${point} is noatime" ;;
      *) acc_fail "${label}: ${point} is not noatime: $(mount_row "${mounts}" "${point}")" ;;
    esac
  done
}

secret_count() { # <sandbox> <token…>: the tokens' occurrences on the writable disk, as short lines
  local id="$1"
  shift
  local pattern
  pattern=$(IFS='|'; printf '%s' "$*")
  # Most of a disk is zeros with no line end, which a grep of the device would hold whole.
  guest "${id}" "tr -c 'a-z0-9-' '\n' < /dev/vdb | grep -cE '^(${pattern})\$' || true" | tail -n 1
}

# What a version must show: every marker its sources wrote, the row its last source wrote in the
# direct subtree, none of their deleted secrets.
check_version() { # <version> <sandbox>
  local version="$1" id="$2" marker tokens count row
  while read -r marker; do
    [[ -n "${marker}" ]] || continue
    acc_expect "${version}: its source's file ${marker}" "${marker}" \
      "$(guest "${id}" "cat /root/agentrun-drill/${marker} 2>/dev/null")"
  done < "${versions}/${version}.markers"
  row="$(cat "${versions}/${version}.row" 2>/dev/null)"
  if [[ -n "${row}" ]]; then
    acc_expect "${version}: the row in the direct subtree" "${row}" \
      "$(guest "${id}" "cat /srv/rows 2>/dev/null" | tail -n 1)"
  fi
  acc_expect "${version}: ${remove} stays removed" absent \
    "$(guest "${id}" "if [ -e '${remove}' ]; then echo present; else echo absent; fi")"
  mapfile -t tokens < "${versions}/${version}.tokens"
  if (( ${#tokens[@]} > 0 )); then
    count=$(secret_count "${id}" "${tokens[@]}")
    acc_expect "${version}: no deleted secret on its disk" 0 "${count:-?}"
  fi
}

# The source's change: a file of its own, the removed directory, a row in the direct subtree, and
# a deleted secret.
change_source() { # <new version> <sandbox> <source version>
  local version="$1" id="$2" source="$3" token count
  succeeds "${version}: its source writes its file" guest "${id}" \
    "mkdir -p /root/agentrun-drill && echo ${version} > /root/agentrun-drill/${version} && sync"
  succeeds "${version}: its source writes a row in the direct subtree" guest "${id}" \
    "echo row-${version} > /srv/rows && sync"
  echo "row-${version}" > "${versions}/${version}.row"
  succeeds "${version}: its source removes ${remove}" guest "${id}" "rm -rf '${remove}' && sync"
  token="secret-$(acc_uuid_v7)"
  succeeds "${version}: its source writes and deletes 4 MiB of a secret" guest "${id}" \
    "yes ${token} | head -c 4194304 > /root/secret && sync && rm -f /root/secret && sync"
  count=$(secret_count "${id}" "${token}")
  if [[ "${count}" =~ ^[0-9]+$ ]] && (( count > 0 )); then
    acc_pass "${version}: the deleted secret is still on the source's disk (${count} times)"
  else
    acc_fail "${version}: the deleted secret is not on the source's disk (${count:-?}): the check below means nothing"
  fi
  { cat "${versions}/${source}.markers" 2>/dev/null; echo "${version}"; } > "${versions}/${version}.markers"
  { cat "${versions}/${source}.tokens" 2>/dev/null; echo "${token}"; } > "${versions}/${version}.tokens"
}

# A publication through the node's own route, polled to its end; then its checks, and the
# version laid out as a node file reads it.
publish() { # <new version> <sandbox> <source version>
  local version="$1" id="$2" source="$3" operation snapshot started answer phase deadline manifest
  operation=$(acc_uuid_v7)
  snapshot=$(drill request "${id}" "${versions}/${source}.source.json" "$(acc_uuid_v7)" "${operation}" \
    "$(acc_uuid_v7)" "$(acc_uuid_v7)" "${origin_id}" "${versions}/${version}.request.json")
  started=$(acc_now_ms)
  if ! answer=$(control POST "/internal/v1/sandboxes/${id}:publish-template" "${versions}/${version}.request.json" 2>&1); then
    acc_fail "${version}: the publication was refused: ${answer}"
    return 1
  fi
  deadline=$(( $(acc_now_ms) + 720000 ))
  phase=
  while (( $(acc_now_ms) < deadline )); do
    control GET "/internal/v1/operations/${operation}/disposition" > "${versions}/${version}.disposition.json" 2>/dev/null
    phase=$(acc_json "${versions}/${version}.disposition.json" phase 2>/dev/null)
    [[ "${phase}" == applied || "${phase}" == failed ]] && break
    sleep 2
  done
  if [[ "${phase}" != applied ]]; then
    acc_fail "${version}: the publication ended ${phase:-unanswered}: $(acc_json "${versions}/${version}.disposition.json" error 2>/dev/null)"
    return 1
  fi
  acc_pass "${version}: published in $(($(acc_now_ms) - started)) ms"
  python3 -I -c 'import json, sys; json.dump(json.load(open(sys.argv[1]))["template_published"], open(sys.argv[2], "w"), indent=2)' \
    "${versions}/${version}.disposition.json" "${versions}/${version}.published.json"
  drill lowers "${versions}/${version}.published.json" > "${versions}/${version}.layers"
  if ! manifest=$(drill lay-out "${versions}/${version}.published.json" "${origin_root}" "${mount_dir}/versions/${version}" 2>&1); then
    acc_fail "${version}: laid out as a node file reads it: ${manifest}"
    return 1
  fi
  printf '%s\n' "${manifest}" > "${versions}/${version}.manifest"
  verdicts "${version} published as" < <(drill published-as "${versions}/${version}.published.json" \
    "${versions}/${source}.layers" "${snapshot}" "${mount_dir}/versions/${version}/blobs")
  acc_unported "${version}: the disk its cut was taken from" \
    "the node's one line of a publication is 'a sandbox's change encoded', which names no disk"
  drill source-of-publication "${versions}/${version}.published.json" "${origin_id}" "${versions}/tools.json" \
    "${versions}/${version}.source.json"
}

register_version() { # <version>: its table in the node file, then a restart
  template_table "${node_toml}" "$1" "$(cat "${versions}/$1.manifest")"
}

# --- the drive-booted source --------------------------------------------------------------------

"${bin}/agentrun-remote-image" publish --dir "${origin_root}/blobs" --origin "${config}/origin.toml" \
  --manifest "${source_digest}" --backend firecracker > "${versions}/overlay.registration.json" \
  2> "${report_dir}/upload.log" \
  || acc_die "the source was not uploaded to the origin: $(tail -n 2 "${report_dir}/upload.log" | tr '\n' ' ')"
# A publication boots its version as a registered one, which pins its tools image and fetches it
# by digest: the node's own drive, stored at the origin, is the image every version here pins.
"${bin}/agentrun-remote-image" publish-tools --origin "${config}/origin.toml" --image "${ACC_TOOLS}" \
  > "${versions}/tools.json" 2> "${report_dir}/tools-upload.log" \
  || acc_die "the tools drive was not uploaded to the origin: $(tail -n 2 "${report_dir}/tools-upload.log" | tr '\n' ' ')"
drill source-of-upload "${versions}/overlay.registration.json" "${versions}/tools.json" "${versions}/overlay.source.json"
: > "${versions}/overlay.markers"
: > "${versions}/overlay.tokens"
acc_pass "the source uploaded to ${origin_id}"

create overlay
source_box="${created}"
[[ -n "${source_box}" ]] || acc_die "no sandbox of the drive-booted template"
acc_pass "a sandbox of the drive-booted template: ${source_box}"
acc_expect "the drive-booted source is served from the template" template "$(acc_json "${created_json}" served_from)"
check_root "the drive-booted source" "${source_box}" "/dev/vdc cached"
change_source served "${source_box}" overlay
publish served "${source_box}" overlay
[[ -f "${versions}/served.manifest" ]] || acc_die "served was not published: no version after it has a source"

# --- the lower mapped ---------------------------------------------------------------------------

acc_toml_set "${node_toml}" remote_block lower_dax '"on"'
register_version served
restart_control "lower_dax on, served registered"
# The node logs no decode: the decoded store is read instead, for a file of each encoded image's
# virtual size.
ACC_OVERLAY_REPORT="${report_dir}/encode.json"
acc_wait_overlay_decoded "${report_dir}/node.log" 300 && acc_pass "the node holds every encoded image decoded"
create served
mapped="${created}"
if [[ -n "${mapped}" ]]; then
  acc_pass "a sandbox of served with its lower mapped: ${mapped}"
  acc_expect "served, mapped: its lower" "/dev/pmem0 direct" "$(lower_of "${mapped}")"
  check_version served "${mapped}"
  # The disk a clone and the lower mapped: both outlive a pause.
  succeeds "served, mapped: paused" tenant pause "${mapped}"
  succeeds "served, mapped: resumed" tenant resume "${mapped}"
  acc_expect "served, mapped: its lower after the resume" "/dev/pmem0 direct" "$(lower_of "${mapped}")"
  read_bytes=$(guest "${mapped}" 'find /usr/bin -type f -exec cat {} + | wc -c')
  if [[ "${read_bytes}" =~ ^[0-9]+$ ]] && (( read_bytes > 0 )); then
    acc_pass "served, mapped: reads through the mapping (${read_bytes} bytes of /usr/bin)"
  else
    acc_fail "served, mapped: did not read through the mapping (${read_bytes})"
  fi
  change_source flat "${mapped}" served
  publish flat "${mapped}" served
else
  acc_fail "no sandbox of served after the restart"
fi
succeeds "the drive-booted source: paused after the restart" tenant pause "${source_box}"
succeeds "the drive-booted source: resumed" tenant resume "${source_box}"
acc_expect "the drive-booted source keeps its lower" "/dev/vdc cached" "$(lower_of "${source_box}")"
succeeds "the drive-booted source: deleted" tenant delete "${source_box}"
[[ -n "${mapped}" ]] && succeeds "served, mapped: deleted" tenant delete "${mapped}"

# --- a third start: what outlives it ------------------------------------------------------------

decoded_before=$(find "${data_dir}/decoded" -maxdepth 1 -name '*.img' -printf '%f\n' 2>/dev/null | sort)
[[ -f "${versions}/flat.manifest" ]] && register_version flat
restart_control "flat registered"
decoded_after=$(find "${data_dir}/decoded" -maxdepth 1 -name '*.img' -printf '%f\n' 2>/dev/null | sort)
gone=$(comm -23 <(printf '%s\n' "${decoded_before}") <(printf '%s\n' "${decoded_after}") | grep -c . || true)
acc_expect "every decoded image outlived the restart ($(grep -c . <<< "${decoded_before}") of them)" 0 "${gone}"
for version in served flat; do
  [[ -f "${versions}/${version}.manifest" ]] || continue
  create "${version}"
  id="${created}"
  if [[ -z "${id}" ]]; then
    acc_fail "${version}: no sandbox of it"
    continue
  fi
  acc_pass "${version}: a sandbox of it after the restart: ${id}"
  mounts=$(guest "${id}" 'cat /proc/self/mounts')
  acc_expect "${version}: /srv" "/dev/vdb ext4" "$(mount_row "${mounts}" /srv | cut -d' ' -f1-2)"
  acc_expect "${version}: its view of the layers" "$(expected_view)" "$(view_of "${id}")"
  check_version "${version}" "${id}"
  succeeds "${version}: deleted" tenant delete "${id}"
done

# --- generations --------------------------------------------------------------------------------

previous=flat
for ((generation = 1; generation <= generations; generation++)); do
  version="gen-${generation}"
  [[ -f "${versions}/${previous}.manifest" ]] || { acc_fail "${version}: ${previous} was not published"; break; }
  create "${previous}"
  id="${created}"
  if [[ -z "${id}" ]]; then
    acc_fail "${version}: no sandbox of ${previous}"
    break
  fi
  check_version "${previous}" "${id}"
  change_source "${version}" "${id}" "${previous}"
  publish "${version}" "${id}" "${previous}" || { tenant delete "${id}" >> "${report_dir}/cli.log" 2>&1; break; }
  succeeds "${version}: its source deleted" tenant delete "${id}"
  count=$(grep -c . "${versions}/${version}.layers")
  if (( count <= 4 )); then
    acc_pass "${version}: holds ${count} layers, at most 4"
  else
    acc_fail "${version}: holds ${count} layers, past the bound of 4"
  fi
  register_version "${version}"
  restart_control "${version} registered"
  previous="${version}"
done
if [[ -f "${versions}/${previous}.manifest" && "${previous}" != flat ]]; then
  create "${previous}"
  id="${created}"
  if [[ -n "${id}" ]]; then
    check_version "${previous}" "${id}"
    succeeds "${previous}: deleted" tenant delete "${id}"
  else
    acc_fail "${previous}: no sandbox of the last generation"
  fi
fi
bound_files=()
for file in "${versions}"/*.layers; do
  [[ "$(grep -c . "${file}")" == 4 ]] && bound_files+=("${file}")
done
if (( ${#bound_files[@]} > 0 )); then
  acc_expect "layers 1 to 3 keep their digests across the ${#bound_files[@]} versions at the bound" 1 \
    "$(drill at-bound "${bound_files[@]}")"
else
  acc_fail "no version reached the bound of four layers"
fi
