---
id: 50
title: "A sentry guest's requests resolve no path within the tenant tree: mounts, placeholders and files land in the guest's own root"
type: feature
labels: [type/feature, area/guest, area/sentry, priority/p1]
status: open
opened: 2026-12-07
milestone: M10
---

## Summary

`docs/guest/boot-contract.md` ("Filesystems in the guest") says the agent of a sentry guest
"resolves every path a request names within the tenant tree", and `docs/sentry/integration.md`
("Detection and the tenant tree") resolves users, programs and mount targets within the tree. The
agent resolves users and programs there (issue 0013), but every other path a request names is taken
in the guest's own root, which in a sentry guest is an empty read-only tmpfs. Found while building
issue 0048: the view of the mounts can only see a mount that lands in the tree.

## Motivation

- A block, NFS, virtio-fs, toolkit or export mount, and an NFS placeholder, is made at the
  request's path in the guest's root: it fails there, or lands where no tenant process sees it.
- An upload, a download and a stat open the request's path in the guest's root: an upload fails
  with `EROFS`, a download reads the agent's files instead of the tenant's.
- The tenant controls the tree's contents, so a path resolved there naively follows a link the
  tenant made, to anywhere in the agent's namespace.

## Current behavior

- `crates/guest/linux-agent/src/storage.rs`: every `MountSys` call takes the request's path as it
  is; `KernelMounts` calls `mount(2)`, `mkdir` and `chown` on it.
- `crates/guest/linux-agent/src/placeholders.rs` (`place_placeholders`): the same.
- `crates/guest/linux-agent/src/platform.rs`: uploads, downloads and stats call
  `agentrun_agent_core::files` with the request's path.
- A disk root's owner is read from the guest's `/etc/passwd` and given in the guest's IDs, not the
  tenant's range.

## Proposed solution

1. Places: in a sentry guest a tenant path `/p` is `<tree>/p`; with the tenant's user namespace a
   tenant ID is the guest's ID plus the range's first.
2. Resolve within the tree on Linux: open each path from a descriptor of the tree with
   `RESOLVE_IN_ROOT`; mount through the opened descriptor; make directories one component at a
   time; refuse a strict unmount of a path that passes a link.
3. The same for uploads, downloads and stats; an atomic upload renames below its directory's
   descriptor, and a file an upload creates is the tenant root's.

## Alternatives considered

- Check each component with `lstat` before a path-based call (as the tenant init does): the init
  runs before any tenant process, but a request runs beside them, so a check leaves a window in
  which a component becomes a link.

## Acceptance criteria

- [ ] In a sentry guest every storage mount and placeholder lands at its place in the tenant tree,
      and the answer names the tenant's path.
- [ ] Uploads, downloads and stats open the tenant's files.
- [ ] A link the tenant made never leads a mount, a made directory, a read or a file operation out
      of the tree.
- [ ] A disk root's owner is the tenant's user, in the tenant's range of IDs.

## References

- `docs/guest/boot-contract.md` ("Filesystems in the guest")
- `docs/sentry/integration.md` ("Detection and the tenant tree", "Mounts")
- Issue 0013 (the agent's own sentry), issue 0048 (the view of the mounts)
