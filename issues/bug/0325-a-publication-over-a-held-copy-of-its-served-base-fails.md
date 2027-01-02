---
id: 325
title: "A sandbox over a served root cannot be published as a version where its node holds the root's decoded copy"
type: bug
labels: [type/bug, area/disk, area/publication, priority/p2]
status: closed
opened: 2027-01-02
closed: 2027-01-02
milestone: none
resolution: "the versions are published on a host with KVM; a reader asks for no descriptor where the base has its name"
---

## Summary

Publishing a changed sandbox as the next version ends with `invalid_request` where its root stands on a served device and its node holds the decoded copy of what the device serves.

## Steps to reproduce

`r2.published-trees` on Firecracker, on a KVM host.

## Expected behavior

The version is published.

## Actual behavior

The child that encodes the change refuses its plan: "the cut's chain: a file breaks its format". The publication fails for good.

## Analysis

The pin of such a cut retains the decoded copy and names it by the name of the device's descriptor, which is the name that the chain's oldest delta holds. Since `a49452a5` (2026-12-31) a reader of a chain over a served device reads the descriptor first. In a pin it read the disk image in its place, whole, and refused it.

The child told the outermost error alone, so the log did not say which file.

## Acceptance criteria

- [x] A reader asks for no descriptor where the base itself has the descriptor's name, and the child tells an error with its causes.
- [x] `r2.published-trees` passes on Cloud Hypervisor, whose nodes publish no version of a guest that runs on. On Firecracker its versions are published and hold every path as it was, once the guest changes the image's files in another way before it changes their ACLs. An ACL as the first change of an image's file is the guest kernel's defect, issue 0309, and the scenario stops there without that help.

## References

- `crates/runtime/chains/src/device.rs`, `crates/runtime/node/src/entry/publish_template.rs`.
