---
id: 309
title: "In a guest, the ACL of a file of the image cannot be changed or removed before the file is written"
type: bug
labels: [type/bug, area/guest, area/kernel, priority/p2]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

`setfacl` on a file that is still in a layer of the image fails in a guest with `Operation not supported`. Once anything else has changed the file, so that it is in the guest's own upper layer, the same call works.

## Motivation

A tenant's program meets it at the first `setfacl` of a file the image brought: a package's install script, a service that grants a group its log directory. The message says that the file system has no ACLs, which is wrong, and there is no sign that a `touch` of the file would help.

## Current behavior

- The scenario `r2.published-trees` stops at its second version: `os.removexattr("/data/acl/file", "system.posix_acl_access")` answers `EOPNOTSUPP` for a file that the first version published with an ACL. Seen on a host with KVM, in a Firecracker guest with the kernel 6.18.48.
- The guest's root is an overlay over EROFS layers (`scripts/guest/kernel/common.config` turns ACLs on in all of them). `ovl_set_acl` (`fs/overlayfs/inode.c` of Linux 6.18) asks the inode that the file has now whether it takes an ACL: `if (!realinode->i_op->set_acl) return -EOPNOTSUPP;`. An EROFS inode is read-only and has no such operation, so the call ends there, before the copy to the upper layer that a few lines later would have made it possible.

- The patch below is the first of `upstream/patches/linux` since 2026-12-26. No guest ran on a kernel built with it yet: the kernels of the last runs were built on 2026-12-21.

## Proposed solution

A patch of the guest kernel: `ovl_set_acl` asks the upper layer, where the ACL goes, and no longer the file's present inode: `d_inode(workdir)->i_op->set_acl`, beside the check of `IS_POSIXACL(d_inode(workdir))` that stands there. Offer it to the kernel's maintainers.

## Alternatives considered

- A copy of the file to the upper layer by the agent before a tenant's `setfacl`: the agent does not see the call.
- Leaving the ACL steps out of the scenario: the published versions are right, and the scenario shows a defect that tenants meet.

## Acceptance criteria

- [ ] In a guest, `setfacl -m u:1000:r` on a file of the image succeeds as its first change, and so do the removal of an ACL and a default ACL on a directory of the image.
- [ ] `r2.published-trees` passes on Firecracker. On 2027-01-02 it passed there with a change of the files' modes before the ACLs, so nothing else of it is missing. Nodes of Cloud Hypervisor publish no version of a guest that runs on.

## References

- `crates/tools/bench/tests/acceptance/published/tree.py`: the changes of the second sandbox.
- `scripts/guest/build-kernel.sh`: the guest kernel's recipes and patches.
