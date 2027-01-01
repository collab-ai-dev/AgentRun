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

## Acceptance criteria

- [ ] The AIO templates of the drills name their prime and the build runs it.
- [x] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
