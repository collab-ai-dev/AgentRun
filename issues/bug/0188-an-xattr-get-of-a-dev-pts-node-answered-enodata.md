---
id: 188
title: "An xattr get of a node of `/dev/pts` answered `ENODATA` where native answers `ENOTSUP`"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (a devpts node keeps no xattr names, judged by its own device)"
---

## Summary

`getxattr("/dev/pts/...", name)` answered `ENODATA` under the sentry; native answers `ENOTSUP` (`EOPNOTSUPP`,
95). `/dev/null` and every other path matched. The census's `xattr` probe differed in 46 lines, all of
`/dev/pts` and `/dev/pts/ptmx`.

## Environment

- Branch `feat/sentry` on base `50f1417e`; the regression's builds.
- The x86_64 KVM lab host, a QEMU guest with the switcher kernel (revision 30); native Linux and the reference
  sentry (sandbox-lab's at `68803deb47`) in the same guest.

## Steps to reproduce

1. Run the differential census's `xattr` probe natively and under the sentry, and compare.

## Expected behavior

`vfs_getxattr` (and set or remove) first runs `xattr_permission`: `user.*` on anything other than a regular file
or directory answers `ENODATA` for a read and `EPERM` for a write; `trusted.*` without `CAP_SYS_ADMIN` answers
`ENODATA` or `EPERM` the same way. Then the filesystem's handlers run. devpts registers none, so the answer is
`EOPNOTSUPP`. The filesystem is that of the node's own device, not that of the tree that shows it.

## Actual behavior

`ENODATA` for a get of any name on a `/dev/pts` node.

## Logs and evidence

46 lines of the `xattr` probe, all of `/dev/pts` and `/dev/pts/ptmx`.

## Analysis

`fs/xattr.rs::tree_keeps(tree, class)` decided from the tree alone. `/dev` is a tmpfs, which keeps `security`,
`trusted`, `user` and the ACLs, so a missing name answers `ENODATA`. The nodes below `/dev/pts` are held by the
`/dev` tree but belong to a devpts instance, whose filesystem keeps no names.

## Fix

Paths are below `crates/sentry/sentry-kernel/src/`.

1. `fs/types.rs`: new `minor_of(dev) -> u32` and `major_of(dev) -> u32`, the inverses of `make_dev`'s packing;
   the file gains its sibling test module `fs/types.test.rs`.
2. `pseudo/trees.rs`: new `is_devpts(dev) -> bool`, true where the major is 0 and the minor is in
   `[DEVPTS_MINOR, DEVPTS_MINOR + DEVPTS_INSTANCES)` (`0xFFF10 .. 0xFFFF0`).
3. `fs/xattr.rs`: `tree_keeps(tree, st: &Stat, class)` takes the node's stat and returns false first when
   `is_devpts(st.dev)`; `sentry_get` passes its stat. The `user` and `trusted` gate in `sentry_get` still runs
   before `tree_keeps`, matching `xattr_permission`'s order.

With issue 0185, an open slave's `fstat` also carries the devpts device, so `fgetxattr` on a slave descriptor
answers the same.

Tests:

- `fs::types::tests::a_device_number_gives_back_its_major_and_minor` (new file `fs/types.test.rs`): a round trip
  over `(0,0)`, `(0,0xFF)`, `(0,0x100)`, `(0,0xFFF10)`, `(0,0xFFFFF)`, `(1,3)`, `(5,2)`, `(136,0)`,
  `(0xFFF,0xFFFFF)`, `(0x1000,1)` and `(0xFFFFF,0xFFFFF)`.
- `fs::xattr::tests::sentry_rules_by_node`: on the new signature, plus a devpts stat (`pts_identity(0,0).0`) that
  keeps neither `Acl` nor `User` under `Tree::Dev`.

Pitfalls: None recorded.

## Proposed next steps

None: fixed.

## Acceptance criteria

- [x] The census `xattr` probe reads as native on both paths (`/dev/pts` and `/dev/pts/ptmx`).

## References

- Code: `crates/sentry/sentry-kernel/src/fs/xattr.rs` (`tree_keeps`, `sentry_get`),
  `crates/sentry/sentry-kernel/src/fs/types.rs` (`minor_of`, `major_of`),
  `crates/sentry/sentry-kernel/src/pseudo/trees.rs` (`is_devpts`, `DEVPTS_INSTANCES`).
- Design: `docs/sentry/io-and-pseudo-files.md` ("/sys and /dev", "Terminals").
- Related: issue 0185 (the slave's devpts device and `pts_identity`).
