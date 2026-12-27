# Open questions: mounts and toolkits

| Field | Value |
|---|---|
| Status | Register. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The gaps that live mounts, toolkits and exports met once the node carried them through captures, restarts and moves, with the reading each took |
| Owner area | decisions |
| Depends on | [decisions/open-questions.md](open-questions.md), [node/mounts.md](../node/mounts.md) |

A part of [open-questions.md](open-questions.md). Each entry is a gap or a conflict that an implementation step met in this design; **Meanwhile** or **Reading taken** names what the implementation does until the owning page decides it.

## Found while asking the capture rules at every capture

### What becomes of an expired sandbox that its mounts keep from pausing

[lifecycle/pause-resume.md](../lifecycle/pause-resume.md#a-nodes-own-pause) said that an own pause never ends the
sandbox and is tried again without end, and [node/mounts.md](../node/mounts.md#captures) that a create refuses an
expiry whose pause the mounts' policy forbids. The engine asked every capture as a pause by a user, so the create
accepted it, the expiry's pause was refused at each sweep, and the sandbox ran on past its time until somebody killed
it. **Reading taken**:

- **Refused where it is asked.** The create, the take and a change of the lifecycle name the captures with no user
  present, and the policy answers for each: the API server before placement, the node before any side effect.
- **A last step.** A pause that the sandbox's own mounts refuse at its expiry ends the sandbox: at once where the policy
  never allows it, and 10 minutes after the deadline where a process holds a mount. The tenant loses the state of a
  sandbox whose time was over; the other choice gives a sandbox no end. A failure of the host is still tried again
  without end: the tenant can do nothing about it.
- **A snapshot holds no live mount.** Under `remount_on_resume` a snapshot kept the parent's NFS mounts, and each fork
  child hung on a server it could not reach. Refusing every fork and snapshot of such a sandbox was the other choice:
  the strict unmount that `detach_on_pause` has already costs a refusal only where a process holds the volume.
