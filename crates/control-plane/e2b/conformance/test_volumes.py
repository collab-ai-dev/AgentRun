"""Volumes through the facade. The facade serves no volume API: `/volumes` and the SDK's `Volume` answer 501.
It serves a create's `volume_mounts`, each the name of a provider's volume,
`<provider>://<volume>[/<subpath>][?secret=<ref>&access=<access>&cache=<bool>]`, which the guest mounts over
NFS, kept out of every checkpoint and mounted again at each resume. A name is checked before any native
operation runs, so every malformed one is a 400; a mounted one needs a provider volume the cell serves
(E2B_COMPAT_VOLUME and its options E2B_COMPAT_VOLUME_QUERY), and its cases skip without one."""

import os
import secrets
import urllib.parse

from e2b import CommandExitException, Sandbox, SandboxException, Volume, VolumeException

import target
from target import Skip, check, equal, raises

MOUNT = "/mnt/conformance"


def provider():
    """The provider the refusal cases name: the run's own where it has one; the name is refused before
    the provider is looked up."""
    volume = target.env("E2B_COMPAT_VOLUME") or "s3://conformance"
    return volume.split("://", 1)[0]


def refused(mounts, what):
    error = raises(SandboxException, lambda: target.create(volume_mounts=mounts), "400:")
    check("volumeMounts" in str(error) or "guest path" in str(error), f"the refusal of {what} names no field: {error}")


def volume():
    """The run's provider volume with its options, or a skip."""
    name = target.env("E2B_COMPAT_VOLUME")
    if not name:
        raise Skip("E2B_COMPAT_VOLUME is unset: the cell serves no provider volume to mount")
    query = target.env("E2B_COMPAT_VOLUME_QUERY")
    return f"{name}?{query}" if query else name


def access():
    query = urllib.parse.parse_qs(target.env("E2B_COMPAT_VOLUME_QUERY") or "")
    return (query.get("access") or [""])[0]


def run(sbx, cmd, **options):
    return sbx.commands.run(cmd, user=target.USER, **options)


def mounted(sbx):
    """The /proc/mounts line of the mount, or a failed check."""
    lines = [line for line in run(sbx, "cat /proc/mounts").stdout.splitlines() if line.split()[1:2] == [MOUNT]]
    check(lines, f"nothing is mounted at {MOUNT}")
    check(lines[-1].split()[2].startswith("nfs"), f"{MOUNT} is not an NFS mount: {lines[-1]}")
    return lines[-1]


# ---------------------------------------------------------------- the volume API


def case_the_volume_api_is_not_served():
    error = raises(VolumeException, lambda: Volume.create("conformance-" + secrets.token_hex(4)))
    check(str(error).startswith("501:"), f"a volume create raised {error}, not a 501")
    key = os.environ["E2B_API_KEY"]
    equal(target.facade("GET", "/volumes", key)[0], 501, "GET /volumes")


# ---------------------------------------------------------------- refusals of a mount


def case_a_mount_name_without_a_provider():
    refused({MOUNT: "conformance"}, "a name without a provider")


def case_a_mount_name_with_an_unknown_option():
    refused({MOUNT: f"{provider()}://conformance?colour=blue"}, "an unknown option")


def case_a_mount_name_with_a_repeated_option():
    refused({MOUNT: f"{provider()}://conformance?access=read_only&access=exclusive"}, "a repeated option")


def case_a_cached_shared_write_mount():
    refused({MOUNT: f"{provider()}://conformance?access=shared_write&cache=true"}, "a cached shared write")


def case_a_subpath_with_a_dot_segment():
    refused({MOUNT: f"{provider()}://conformance/a/../b"}, "a `..` subpath")


def case_a_mount_at_a_reserved_path():
    refused({"/proc/conformance": f"{provider()}://conformance"}, "a reserved guest path")


def case_nested_mount_paths():
    name = f"{provider()}://conformance"
    refused({"/mnt/outer": name, "/mnt/outer/inner": name}, "nested paths")


def case_more_than_16_mounts():
    refused({f"/mnt/v{i}": f"{provider()}://conformance" for i in range(17)}, "17 mounts")


# ---------------------------------------------------------------- a mounted volume


def case_a_volume_is_mounted():
    sbx = target.create(volume_mounts={MOUNT: volume()})
    line = mounted(sbx)
    run(sbx, f"ls {MOUNT} >/dev/null")
    return line


def case_a_volume_takes_its_access():
    sbx = target.create(volume_mounts={MOUNT: volume()})
    probe = f"{MOUNT}/conformance-{secrets.token_hex(4)}"
    if access() == "read_only":
        raises(CommandExitException, lambda: run(sbx, f"echo x > {probe}"))
        return "a read-only mount refuses a write"
    text = secrets.token_hex(16)
    run(sbx, f"printf %s {text} > {probe}")
    try:
        equal(sbx.files.read(probe), text, "the file written to the volume, read back")
    finally:
        run(sbx, f"rm -f {probe}")
    return f"a {access() or 'default'} mount takes a write"


def case_a_volume_is_mounted_again_after_a_resume():
    name = volume()
    if access() == "read_only":
        raise Skip("the run's volume is read-only: nothing written before the pause can be read after it")
    sbx = target.create(volume_mounts={MOUNT: name})
    probe, text = f"{MOUNT}/conformance-{secrets.token_hex(4)}", secrets.token_hex(16)
    run(sbx, f"printf %s {text} > {probe}")
    sbx.pause()
    same = Sandbox.connect(sbx.sandbox_id, timeout=120)
    try:
        mounted(same)
        equal(same.files.read(probe), text, "the volume's file after a pause and a resume")
    finally:
        run(same, f"rm -f {probe}")


def case_the_detail_names_the_volume_mounts():
    sbx = target.create(volume_mounts={MOUNT: volume()})
    mounts = sbx.get_info().volume_mounts
    if not mounts:
        raise Skip("not served: the facade's sandbox detail answers no volumeMounts, so the SDK's info lists none")
    check(any(m.get("path") == MOUNT for m in mounts), f"the detail's volume mounts name no {MOUNT}: {mounts}")


CASES = [
    case_the_volume_api_is_not_served,
    case_a_mount_name_without_a_provider,
    case_a_mount_name_with_an_unknown_option,
    case_a_mount_name_with_a_repeated_option,
    case_a_cached_shared_write_mount,
    case_a_subpath_with_a_dot_segment,
    case_a_mount_at_a_reserved_path,
    case_nested_mount_paths,
    case_more_than_16_mounts,
    case_a_volume_is_mounted,
    case_a_volume_takes_its_access,
    case_a_volume_is_mounted_again_after_a_resume,
    case_the_detail_names_the_volume_mounts,
]
