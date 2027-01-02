---
id: 256
title: "A template's start has no prime: a startup build runs only its settle commands"
type: feature
labels: [type/feature, area/node, priority/p3]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

The AIO images need commands that run after the application is ready and before the capture, whose failure fails the build. A template's start has only settle commands.

## Proposed solution

A `prime` list in the start contract (`specs/` first), run between readiness and settle, with its own bound.

## State

The start contract has `prime`, and a startup build runs it. `scripts/aio-templates.sh` names one for each AIO template: the business's service, a shell command, and a file read, listed and removed. The commands were run against a small stand-in of the gateway, not in a guest: a build of such a template has yet to run.

The commands themselves ran in real guests on 2027-01-02, by the scenario `further.41-primed-template` (two passes each on Firecracker and on Cloud Hypervisor, x86_64, nested KVM). A startup build runs them in their order once the application is ready, as its user, in its directory and with its environment. A restore from the checkpoint holds what they left on the disk and in memory, once; a boot holds none of it. A command that fails and one that runs past its time each end the build, with the command's number and what it said, and no checkpoint is left. What is open is a build of an AIO image, which is a download of several GB.

## Acceptance criteria

- [ ] The AIO templates of the drills name their prime and the build runs it.
- [x] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
