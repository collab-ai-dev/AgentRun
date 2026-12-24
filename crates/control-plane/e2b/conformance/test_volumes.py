"""Volumes through the facade. The facade serves no volume API: `/volumes` and the SDK's `Volume` answer 501.
It serves a create's `volume_mounts`, each the name of a provider's volume,
`<provider>://<volume>[/<subpath>][?secret=<ref>&access=<access>&cache=<bool>&cache_secs=<s>&cache_lookups=<all|positive>&hold_budget_ms=<ms>]`,
which the guest mounts over NFS, kept out of every checkpoint and mounted again at each resume; a cached mount
keeps attributes up to its `cache_secs` and the lookups it names, and the sandbox's hold before each pause
(one `hold_budget_ms` for the sandbox) writes back what was stored through a mapping. A name is checked before any native
operation runs, so every malformed one is a 400; a mounted one needs a provider volume the cell serves
(E2B_COMPAT_VOLUME and its options E2B_COMPAT_VOLUME_QUERY), and its cases skip without one."""

import os
import secrets
import shlex
import urllib.parse

from e2b import CommandExitException, Sandbox, SandboxException, Volume, VolumeException

import target
from target import Skip, check, equal, eventually, needs, raises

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


def named(*options):
    """The run's provider volume with its secret and `options` in place of its own, or a skip."""
    name = target.env("E2B_COMPAT_VOLUME")
    if not name:
        raise Skip("E2B_COMPAT_VOLUME is unset: the cell serves no provider volume to mount")
    query = urllib.parse.parse_qs(target.env("E2B_COMPAT_VOLUME_QUERY") or "")
    secret = [f"secret={query['secret'][0]}"] if query.get("secret") else []
    return f"{name}?{'&'.join(secret + list(options))}"


def python(sbx, program, *args):
    """Runs a Python program in the guest; answers its standard output, stripped."""
    argv = " ".join(shlex.quote(arg) for arg in args)
    return run(sbx, f"python3 -c {shlex.quote(program)} {argv}").stdout.strip()


# Stores `size` bytes of 1 through a shared mapping of `path`, leaves them dirty and holds the mapping until
# `<flag>.go` exists, having made `<flag>.ready`.
STORE_AND_HOLD = """
import mmap, os, sys, time
path, size, flag = sys.argv[1], int(sys.argv[2]), sys.argv[3]
with open(path, "w+b") as handle:
    handle.truncate(size)
    mapped = mmap.mmap(handle.fileno(), size)
    mapped[:] = b"\\x01" * size
    open(flag + ".ready", "w").close()
    while not os.path.exists(flag + ".go"):
        time.sleep(0.2)
"""

# The size of a file and how many of its bytes are 1.
COUNT = """
import sys
data = open(sys.argv[1], "rb").read()
print(len(data), data.count(1))
"""


def dirty_kib(sbx):
    line = [line for line in run(sbx, "cat /proc/meminfo").stdout.splitlines() if line.startswith("Dirty:")]
    return int(line[0].split()[1]) if line else 0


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


@needs("guest")
def case_a_volume_is_mounted():
    sbx = target.create(volume_mounts={MOUNT: volume()})
    line = mounted(sbx)
    run(sbx, f"ls {MOUNT} >/dev/null")
    return line


@needs("guest")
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


@needs("guest")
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


@needs("guest")
def case_a_cached_volume_keeps_its_bounds_and_its_mapped_stores_through_a_pause():
    if access() == "read_only":
        raise Skip("the run's volume is read-only: a mount of it takes no write")
    name = named("access=exclusive", "cache=true", "cache_secs=600", "cache_lookups=positive", "hold_budget_ms=30000")
    sbx = target.create(volume_mounts={MOUNT: name})
    if not run(sbx, "command -v python3 || true").stdout.strip():
        raise Skip("the template's image has no python3 to store through a mapping with")
    options = mounted(sbx).split()[3].split(",")
    for option in ("acregmax=600", "acdirmax=600", "lookupcache=pos", "nocto", "sync"):
        check(option in options, f"the cached mount lacks {option}: {options}")
    check("noac" not in options, f"the cached mount holds noac: {options}")
    tag = secrets.token_hex(4)
    written, mapped, flag = f"{MOUNT}/conformance-{tag}.txt", f"{MOUNT}/conformance-{tag}.bin", f"/tmp/mapped-{tag}"
    text = secrets.token_hex(64)
    sbx.files.write(written, text)
    # Stored through a mapping its program holds, and left dirty: the pause's hold writes it back.
    sbx.commands.run(
        f"python3 -c {shlex.quote(STORE_AND_HOLD)} {mapped} {1 << 20} {flag}", background=True, user=target.USER
    )
    check(eventually(lambda: run(sbx, f"test -e {flag}.ready && echo y || true").stdout == "y\n", 15), "the store through the mapping did not start within 15 s")
    check(dirty_kib(sbx) >= 1024, "the stored pages were written back before the pause: the hold proves nothing")
    sbx.pause()
    same = Sandbox.connect(sbx.sandbox_id, timeout=120)
    try:
        equal(same.files.read(written), text, "the written file after a pause and a resume")
        equal(python(same, COUNT, mapped), f"{1 << 20} {1 << 20}", "the bytes stored through the mapping")
        check("acregmax=600" in mounted(same).split()[3].split(","), "the bound is not mounted again at the resume")
    finally:
        run(same, f"touch {flag}.go; rm -f {written} {mapped}")


def case_mounts_that_name_two_hold_budgets():
    # The mounts are named before the refusal is awaited, so nothing else is taken for it.
    mounts = {
        "/mnt/one": f"{provider()}://conformance?access=exclusive&hold_budget_ms=30000",
        "/mnt/two": f"{provider()}://conformance-two?access=exclusive&hold_budget_ms=20000",
    }
    error = raises(SandboxException, lambda: target.create(volume_mounts=mounts), "400:")
    check("one value" in str(error), f"the refusal of two budgets does not say the budget is one value: {error}")


@needs("guest")
def case_a_hold_budget_past_its_bound():
    # The bound is checked by the create behind the facade, which the simulated one does not have.
    mounts = {MOUNT: f"{provider()}://conformance?access=exclusive&hold_budget_ms=600001"}
    error = raises(SandboxException, lambda: target.create(volume_mounts=mounts), "400:")
    check("hold_budget_ms" in str(error), f"the refusal does not name hold_budget_ms: {error}")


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
    case_a_cached_volume_keeps_its_bounds_and_its_mapped_stores_through_a_pause,
    case_mounts_that_name_two_hold_budgets,
    case_a_hold_budget_past_its_bound,
    case_the_detail_names_the_volume_mounts,
]
