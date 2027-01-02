---
id: 268
title: "The published environment file is not in the tenant's /run"
type: bug
labels: [type/bug, area/guest, priority/p3]
status: closed
opened: 2026-12-24
closed: 2027-01-02
milestone: none
resolution: "The tenant's tree has the directory read-only, and the three steps of the drill pass on a real host."
---

## Summary

The agent publishes `/run/agentrun/environment.env` in the guest's own `/run`. A command that runs in the tenant's tree sees another `/run` and does not find the file.

## Expected behavior

A read-only bind of the directory into the tenant's tree, or a decision that a tenant reads its environment from its process alone, with the page and the drill changed to it.

## State

The agent's tenant init binds the directory read-only into the tenant's tree, and the directory and the file are the tenant's root's. `agentrun-agent --env-exec` finds the file there. Three steps of the drill look at it.

## Acceptance criteria

- [x] The step "the published environment is a file of the tenant's /run" of `scripts/sentry-acceptance.sh` runs and passes. On 2027-01-02, with the two beside it, in three drills on Firecracker: as the sentry ships, with a range of ids of the tenant's own, and with its rare socket features closed.
- [x] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
