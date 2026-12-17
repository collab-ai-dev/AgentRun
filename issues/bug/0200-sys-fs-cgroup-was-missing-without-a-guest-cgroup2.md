---
id: 200
title: "`/sys/fs/cgroup` was missing where the guest had no cgroup2 mounted"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (an empty /sys/fs/cgroup with no guest cgroup2; a fresh sysfs sees past a mount on it)"
---

## Summary

In the census guest, which has no cgroup2 on `/sys/fs/cgroup`, `ls -la /sys/fs/cgroup` printed "No such file or
directory" under the sentry; native lists an empty directory. Where cgroup2 is mounted, the listing was right. Once
the directory existed, gVisor's `MountTest.UserNamespaceSysfsMountOverEmptyDir` stopped skipping and failed, until
the reveal rule learned that a mount on `fs/cgroup` hides nothing.

## Environment

- Branch `feat/sentry` on base `50f1417e`; the regression's builds.
- The x86_64 KVM lab host, a QEMU guest with the switcher kernel (revision 30) and no cgroup2 mounted; native Linux
  and the reference sentry (sandbox-lab's at `68803deb47`) in the same guest.

## Steps to reproduce

1. Run the census's `xattr-probe` (`ls -la /sys/fs/cgroup` answered status 2).
2. A census workload that prints the listing's errors.

## Expected behavior

- Sysfs creates `/sys/fs/cgroup` as a permanently empty mount-point directory (`sysfs_create_mount_point`),
  whether or not cgroup2 is mounted on it. The design (`docs/sentry/io-and-pseudo-files.md` "/sys and /dev"): with
  no cgroup of the sentry, empty. Names below it still answer `ENOENT`.
- The kernel's `mount_too_revealing` and `mnt_already_visible`: a fresh `proc` or `sysfs` in a child user
  namespace is allowed only if an existing mount of the whole tree is fully visible, but a locked child mount on a
  permanently empty directory (`is_empty_dir_inode`) does not count as hiding content. Sysfs's `fs/cgroup` is such
  a directory, as is proc's `fs`.

## Actual behavior

`ls -la /sys/fs/cgroup`: "No such file or directory" (status 2).

## Logs and evidence

The census `xattr-probe` differed in two lines after issue 0197; both were this.

## Analysis

`pseudo/trees.rs::guest_sys_node` and `list` asked the guest's cgroup tree
(`HostIo::guest_sys(SysTree::Cgroup, "")`) for the directory itself and passed its `ENOENT` on.

## Fix

Paths are below `crates/sentry/sentry-kernel/src/`.

1. `pseudo/trees.rs`, `guest_sys_node`: any error of `guest_sys` for `(SysTree::Cgroup, "")` answers
   `Node::Dir(Dir::GuestSys(Cgroup, ""))`.
2. `pseudo/trees.rs`, `list`, `Dir::GuestSys`: the same error for the cgroup root lists as
   `GuestSys::Dir(Vec::new())`.
3. `fs/mount.rs`, `reveal_rule`: the cover test, formerly `!(tree == Tree::Proc && rest == b"fs")`, becomes
   `!below(&m.path, &c.path).is_some_and(|rest| hides_nothing(tree, rest))`, with the new
   `hides_nothing(tree, rest)` matching `(Proc, "fs")` and `(Sys, "fs/cgroup")`.
4. `testhost/io.rs`: new `IoScript.no_cgroup: AtomicBool` (reached as `host.io.no_cgroup`); when set,
   `guest_sys(Cgroup, ...)` answers `ENOENT`.

Tests:

- `pseudo::trees::tests::the_cgroup_directory_with_no_cgroup2_is_empty` (new): with `no_cgroup` set,
  `/fs/cgroup` resolves to a directory whose listing is empty, and `/fs/cgroup/memory.max` is an error. It fails
  without the fix.
- `fs::mount::tests::a_fresh_sysfs_of_a_child_user_namespace_sees_past_a_mount_on_its_cgroup_place` (new): with a
  tmpfs on `/sys/fs/cgroup`, then `unshare(CLONE_NEWUSER | CLONE_NEWNS | CLONE_NEWNET)`, mounting `sysfs` on
  `/mnt` with `nosuid, nodev, noexec` succeeds (fails without the change); with the tmpfs on `/sys/kernel` it
  answers `EPERM`.

Pitfalls:

- Any error from the host's cgroup read of the root counts as "no cgroup2", not only `ENOENT`.

## Proposed next steps

None: fixed.

## Acceptance criteria

- [x] `xattr-probe` matches native.
- [x] gVisor's `MountTest.UserNamespaceSysfsMountOverEmptyDir`, which stopped skipping once `/sys/fs/cgroup` was
  present and failed at first (regression run `ar6`), passes with the reveal-rule change.

## References

- Code: `crates/sentry/sentry-kernel/src/pseudo/trees.rs` (`guest_sys_node`, `list`),
  `crates/sentry/sentry-kernel/src/fs/mount.rs` (`reveal_rule`, `hides_nothing`),
  `crates/sentry/sentry-kernel/src/testhost/io.rs` (`IoScript.no_cgroup`).
- Design: `docs/sentry/io-and-pseudo-files.md` ("/sys and /dev", an empty `/sys/fs/cgroup`),
  `docs/sentry/files-and-paths.md` ("mount").
- Related: issue 0197 (the other `xattr-probe` lines), issue 0195 (the cgroup2 line of `mountinfo`).
